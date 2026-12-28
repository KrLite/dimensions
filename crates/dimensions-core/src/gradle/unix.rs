use super::{Job, read_output};
use std::{
    io::{self, BufReader, PipeReader, Read},
    os::fd::AsRawFd,
    process::{Child, ExitStatus},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(100);
const TERM_GRACE: Duration = Duration::from_secs(2);
const DRAIN: Duration = Duration::from_secs(3);

pub(super) fn run(
    child: &mut Child,
    pipe: PipeReader,
    job: &Job,
    discover: bool,
) -> io::Result<(ExitStatus, Vec<String>)> {
    let abort = AtomicBool::new(false);
    thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let input = OutputPipe {
                pipe,
                abort: &abort,
            };
            read_output(BufReader::new(input), job, discover)
        });
        let result = wait(child, job, || reader.is_finished());
        abort.store(true, Ordering::Release);
        let tasks = reader.join().unwrap();
        Ok((result?, tasks?))
    })
}

fn wait(child: &mut Child, job: &Job, drained: impl Fn() -> bool) -> io::Result<ExitStatus> {
    let mut deadline = None;
    let mut cancelled = false;
    loop {
        if !cancelled && job.stop.load(Ordering::Acquire) {
            job.output.lock().unwrap().cancelled = true;
            if let Err(error) = stop_group(child) {
                // A failed group signal must not leave us waiting on a live wrapper.
                child.kill().map_err(|kill| {
                    io::Error::other(format!("{error}; stopping Gradle wrapper: {kill}"))
                })?;
                child.wait()?;
                return Err(error);
            }
            cancelled = true;
            deadline = Some(Instant::now() + DRAIN);
        } else if deadline.is_none() && wrapper_exited(child)? {
            deadline = Some(Instant::now() + DRAIN);
        }
        if deadline.is_some_and(|end| drained() || Instant::now() >= end) {
            return child.wait();
        }
        thread::sleep(POLL);
    }
}

fn wrapper_exited(child: &Child) -> io::Result<bool> {
    // Keep the leader unreaped until the last possible group signal, even if
    // only a descendant still holds the output pipe. This pins the group ID.
    let mut info = unsafe { std::mem::zeroed::<libc::siginfo_t>() };
    loop {
        let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
        if unsafe { libc::waitid(libc::P_PID, child.id(), &mut info, flags) } == 0 {
            return Ok(info.si_signo != 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn stop_group(child: &Child) -> io::Result<()> {
    let group = child.id() as libc::pid_t;
    if !signal(group, libc::SIGTERM)? {
        return Ok(());
    }
    let start = Instant::now();
    while start.elapsed() < TERM_GRACE {
        thread::sleep(POLL);
        if !signal(group, 0)? {
            return Ok(());
        }
    }
    signal(group, libc::SIGKILL)?;
    Ok(())
}

fn signal(group: libc::pid_t, sig: libc::c_int) -> io::Result<bool> {
    // SAFETY: the wrapper was spawned with process_group(0) and is not reaped.
    if unsafe { libc::killpg(group, sig) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        return Ok(false);
    }
    Err(io::Error::other(format!(
        "Gradle group signal {sig}: {error}"
    )))
}

// A process outside the group can inherit the pipe. Bound even a blocked
// read so no output thread survives the job or writes after its final status.
struct OutputPipe<'a> {
    pipe: PipeReader,
    abort: &'a AtomicBool,
}

impl Read for OutputPipe<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut fd = libc::pollfd {
            fd: self.pipe.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        while !self.abort.load(Ordering::Acquire) {
            // SAFETY: fd borrows the only reader, which stays open across poll.
            match unsafe { libc::poll(&mut fd, 1, POLL.as_millis() as i32) } {
                0 => continue,
                -1 => {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::Interrupted {
                        return Err(error);
                    }
                }
                _ => return self.pipe.read(buf),
            }
        }
        Err(io::Error::other("Gradle output did not close"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
    };

    #[test]
    fn invalid_group_signal_is_not_treated_as_an_empty_group() {
        let mut child = Command::new("/bin/cat")
            .env_clear()
            .stdin(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let result = signal(child.id() as libc::pid_t, -1);
        // wait closes stdin, letting cat exit without another signal.
        child.wait().unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn inherited_open_pipe_does_not_block_completion_forever() {
        let mut child = Command::new("/bin/sh")
            .env_clear()
            .args(["-c", "exit 0"])
            .process_group(0)
            .spawn()
            .unwrap();
        let (reader, _open_writer) = io::pipe().unwrap();
        let job = super::super::tests::job();
        let error = run(&mut child, reader, &job, false).unwrap_err();
        assert_eq!(error.to_string(), "Gradle output did not close");
        assert!(child.wait().unwrap().success());
    }
}
