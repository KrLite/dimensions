use crate::{diagnostics, gradle_project};
#[cfg(any(windows, all(unix, test)))]
use std::time::Duration;
use std::{
    collections::VecDeque,
    fs,
    io::{self, BufRead},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
#[cfg(windows)]
use std::{io::BufReader, process::Child};

const LIMIT: usize = 64 * 1024;
const MAX_DISCOVERY: usize = 4 * 1024 * 1024;
const MAX_LINE: usize = 16 * 1024;

pub struct Status {
    pub finished: bool,
    pub success: bool,
    pub cancelled: bool,
    pub output: String,
    pub tasks: Vec<String>,
    pub culprit: i32,
    pub advice: String,
    pub diagnostic_code: Option<&'static str>,
}

#[derive(Default)]
struct Output {
    lines: VecDeque<String>,
    bytes: usize,
    tasks: Vec<String>,
    result: Option<bool>,
    cancelled: bool,
}
impl Output {
    fn push(&mut self, line: String) {
        while self.bytes + line.len() > LIMIT || self.lines.len() >= 1024 {
            let Some(front) = self.lines.pop_front() else {
                break;
            };
            self.bytes -= front.len();
        }
        self.bytes += line.len();
        self.lines.push_back(line);
    }
    fn status(&self) -> Status {
        let output = self.lines.iter().map(String::as_str).collect::<String>();
        let mut advice = String::new();
        let mut diagnostic_code = None;
        let mut culprit = -1;
        if self.result == Some(false) && !self.cancelled {
            let (location, failure) = diagnostics::analyze(&output);
            let line = output
                .lines()
                .position(|s| s.contains("error:") || s.contains("错误:") || s.starts_with("e: "))
                .or(location)
                .or_else(|| output.lines().position(|s| s.contains(" FAILED")))
                .or_else(|| {
                    output
                        .lines()
                        .position(|s| s.contains("What went wrong") || s.contains("FAILURE:"))
                });
            if let Some(n) = line {
                culprit = n as i32;
            }
            advice = failure.advice().unwrap_or_default().to_owned();
            diagnostic_code = failure.code();
        }
        Status {
            output,
            finished: self.result.is_some(),
            success: self.result == Some(true),
            cancelled: self.cancelled,
            tasks: self.tasks.clone(),
            advice,
            diagnostic_code,
            culprit,
        }
    }
}

struct Job {
    id: String,
    output: Mutex<Output>,
    stop: AtomicBool,
}
static CURRENT: Mutex<Option<Arc<Job>>> = Mutex::new(None);

fn find(id: &str) -> Result<Arc<Job>, String> {
    CURRENT
        .lock()
        .unwrap()
        .as_ref()
        .filter(|job| job.id == id)
        .cloned()
        .ok_or_else(|| "Gradle task no longer available".into())
}
pub fn status(id: &str) -> Result<Status, String> {
    Ok(find(id)?.output.lock().unwrap().status())
}
pub fn cancel(id: &str) -> Result<(), String> {
    find(id)?.stop.store(true, Ordering::Release);
    Ok(())
}

// Invoke the wrapper entry point directly. No command interpreter and no system
// Gradle: the selected project owns the distribution, toolchains and run DSL.
fn command(root: &Path, task: &str, java_home: &Path) -> Result<Command, String> {
    if !task.is_empty() && !gradle_project::valid_task(task) {
        return Err("Invalid Gradle task path".into());
    }
    let home = if !java_home.as_os_str().is_empty() {
        let bundle = java_home.join("Contents/Home");
        Some(if bundle.is_dir() {
            bundle
        } else {
            java_home.to_owned()
        })
    } else {
        std::env::var_os("JAVA_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    };
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let mut cmd = if let Some(home) = home {
        let java = home.join("bin").join(exe);
        if !java.is_absolute() || !java.is_file() {
            return Err("Select a JDK containing bin/java".into());
        }
        let mut cmd = Command::new(java);
        cmd.env("JAVA_HOME", home);
        cmd
    } else {
        Command::new(exe)
    };
    cmd.env_remove("DIMENSIONS_CURSEFORGE_API_KEY");
    cmd.current_dir(root).args([
        "-Dorg.gradle.appname=gradlew",
        "-classpath",
        "gradle/wrapper/gradle-wrapper.jar",
        "org.gradle.wrapper.GradleWrapperMain",
        "--console=plain",
        "--no-daemon",
    ]);
    if task.is_empty() {
        cmd.args(["tasks", "--all"]);
    } else {
        cmd.arg(task);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}

pub fn wrapper_id(root: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for file in ["gradle-wrapper.jar", "gradle-wrapper.properties"] {
        let path = root.join("gradle/wrapper").join(file);
        let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
        if size > 8 * 1024 * 1024 {
            return Err("Gradle wrapper is too large".into());
        }
        hash.update(size.to_be_bytes());
        if io::copy(
            &mut std::io::Read::take(fs::File::open(path).map_err(|e| e.to_string())?, size + 1),
            &mut hash,
        )
        .map_err(|e| e.to_string())?
            != size
        {
            return Err("Wrapper changed".into());
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn start(root: &Path, task: &str, java_home: &Path, wrapper: &str) -> Result<String, String> {
    let project = gradle_project::inspect(root)?;
    if root != project.root {
        return Err("Project moved. Select it again.".into());
    }
    if wrapper_id(root)? != wrapper {
        return Err("Gradle wrapper changed. Select the project again.".into());
    }
    let cmd = command(&project.root, task, java_home)?;
    let mut current = CURRENT.lock().unwrap();
    if current
        .as_ref()
        .is_some_and(|job| job.output.lock().unwrap().result.is_none())
    {
        return Err("A Gradle task is already running".into());
    }
    let id = uuid::Uuid::now_v7().to_string();
    let job = Arc::new(Job {
        id: id.clone(),
        output: Mutex::default(),
        stop: AtomicBool::new(false),
    });
    let discover = task.is_empty();
    let worker = job.clone();
    thread::Builder::new()
        .name("Gradle".into())
        .spawn(move || {
            let result = execute(cmd, &worker, discover);
            let mut output = worker.output.lock().unwrap();
            if let Err(e) = &result {
                output.push(diagnostics::redact(&format!("Gradle: {e}\n")));
            }
            output.result = Some(matches!(result, Ok(true)));
        })
        .map_err(|e| e.to_string())?;
    *current = Some(job);
    Ok(id)
}

fn read_output(mut reader: impl BufRead, job: &Job, discover: bool) -> io::Result<Vec<String>> {
    let mut discover_text = String::new();
    let mut buf = Vec::new();
    let mut truncated = false;
    loop {
        let chunk = reader.fill_buf()?;
        let eof = chunk.is_empty();
        let end = chunk.iter().position(|b| *b == b'\n');
        let count = end.unwrap_or(chunk.len());
        if buf.len() + count > MAX_LINE {
            truncated = true;
        } else if !truncated {
            buf.extend_from_slice(&chunk[..count]);
        }
        reader.consume(count + usize::from(end.is_some()));
        if end.is_none() && !eof {
            continue;
        }
        if eof && buf.is_empty() && !truncated {
            break;
        }
        let mut line = if truncated {
            "[long line omitted]".into()
        } else {
            String::from_utf8_lossy(&buf)
                .trim_end_matches('\r')
                .to_owned()
        };
        line.push('\n');
        if discover && discover_text.len() <= MAX_DISCOVERY {
            discover_text.push_str(&line);
        }
        job.output.lock().unwrap().push(diagnostics::redact(&line));
        buf.clear();
        truncated = false;
        if eof {
            break;
        }
    }
    if discover_text.len() > MAX_DISCOVERY {
        return Err(io::Error::other("Gradle task listing exceeds 4 MiB"));
    }
    Ok(if discover {
        gradle_project::tasks(&discover_text)
    } else {
        vec![]
    })
}

fn execute(mut cmd: Command, job: &Arc<Job>, discover: bool) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let (reader, pipe) = io::pipe()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(pipe.try_clone()?)
        .stderr(pipe)
        .spawn()?;
    drop(cmd);
    #[cfg(unix)]
    let (result, tasks) = unix::run(&mut child, reader, job, discover)?;
    #[cfg(windows)]
    let (result, tasks) = run_windows(&mut child, reader, job, discover)?;
    let mut output = job.output.lock().unwrap();
    if output.cancelled {
        return Ok(false);
    }
    if result.success() {
        output.tasks = tasks;
    } else {
        output.push(format!("Gradle: {result}\n"));
    }
    Ok(result.success())
}

#[cfg(unix)]
mod unix;

#[cfg(windows)]
fn run_windows(
    child: &mut Child,
    reader: io::PipeReader,
    job: &Arc<Job>,
    discover: bool,
) -> io::Result<(std::process::ExitStatus, Vec<String>)> {
    let tree = match ProcessTree::attach(child) {
        Ok(tree) => tree,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let monitor = job.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    thread::spawn(move || {
        let _ = tx.send(read_output(BufReader::new(reader), &monitor, discover));
    });
    let result = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if job.stop.load(Ordering::Acquire) {
            job.output.lock().unwrap().cancelled = true;
            tree.stop(child)?;
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(100));
    };
    let tasks = rx
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| io::Error::other("Gradle output did not close"))??;
    Ok((result, tasks))
}

#[cfg(windows)]
struct ProcessTree(std::os::windows::io::OwnedHandle);
#[cfg(windows)]
impl ProcessTree {
    fn attach(child: &Child) -> io::Result<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: wrap the newly created handle once; the child is borrowed.
        unsafe {
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(raw);
            if AssignProcessToJobObject(raw, child.as_raw_handle()) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(handle))
        }
    }
    fn stop(&self, _: &mut Child) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn job() -> Job {
        Job {
            id: "local".into(),
            output: Mutex::default(),
            stop: AtomicBool::new(false),
        }
    }
    #[test]
    fn bounded_redacted_output_keeps_the_failure_line() {
        let input = format!(
            "{}\n--accessToken private\n> Task :forge:runClient FAILED\nline",
            "x".repeat(MAX_LINE + 1)
        );
        let job = job();
        read_output(input.as_bytes(), &job, false).unwrap();
        let mut log = job.output.lock().unwrap();
        log.result = Some(false);
        let report = log.status();
        assert_eq!(report.culprit, 2);
        assert_eq!(
            report.output,
            "[long line omitted]\n[redacted]\n> Task :forge:runClient FAILED\nline\n"
        );
    }
    #[test]
    fn show_the_compiler_error_instead_of_the_summary() {
        let mut log = Output::default();
        log.push("> Task :forge:compileJava FAILED\n".into());
        log.push("Example.java:2: 错误: unexpected token\n".into());
        log.result = Some(false);
        assert_eq!(log.status().culprit, 1);
    }

    #[cfg(unix)]
    #[test]
    fn normal_exit_drains_output_and_reports_wrapper_status() {
        let mut cmd = Command::new("/bin/sh");
        cmd.env_clear().args(["-c", "printf 'done'; exit 7"]);
        let job = Arc::new(job());
        assert!(!execute(cmd, &job, false).unwrap());
        let status = job.output.lock().unwrap().status();
        assert!(!status.cancelled);
        assert_eq!(status.output, "done\nGradle: exit status: 7\n");
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_stops_term_ignoring_descendant_and_drains_final_output() {
        let mut cmd = Command::new("/bin/sh");
        cmd.env_clear().args([
            "-c",
            r#"
            trap 'printf "wrapper stopped"; exit 0' TERM
            (trap '' TERM; echo ready; exec /bin/sleep 12) &
            wait
        "#,
        ]);
        let job = Arc::new(job());
        let start = std::time::Instant::now();
        thread::scope(|scope| {
            let worker = scope.spawn(|| execute(cmd, &job, false));
            while job.output.lock().unwrap().lines.is_empty()
                && !worker.is_finished()
                && start.elapsed() < Duration::from_secs(3)
            {
                thread::sleep(Duration::from_millis(10));
            }
            job.stop.store(true, Ordering::Release);
            assert!(!worker.join().unwrap().unwrap());
        });
        // Only the descendant holds the pipe after the wrapper exits. Its EOF
        // flushes the unterminated last line, well before sleep's natural exit.
        let status = job.output.lock().unwrap().status();
        assert!(status.cancelled);
        assert_eq!(status.output, "ready\nwrapper stopped\n");
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn rejects_options_and_preserves_module_path() {
        let root = std::env::temp_dir();
        let fake = root.join("no such jdk");
        assert!(command(&root, "runClient", &fake).is_err());
        assert!(command(&root, "--init-script", Path::new("")).is_err());
        let wrapper = command(&root, ":neoforge:runGameTestServer", Path::new("")).unwrap();
        assert_eq!(
            wrapper.get_args().last().unwrap(),
            ":neoforge:runGameTestServer"
        );
    }
}
