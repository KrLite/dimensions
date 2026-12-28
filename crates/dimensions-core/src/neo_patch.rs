use crate::preferences::checked_metadata;
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsString,
    fs::{self, File, TryLockError},
    io::{self, BufReader, ErrorKind, Read, Seek, Write},
    path::{self, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use zip::ZipArchive;

const MAX_JAR: u64 = 256 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(50);

fn patched(version: &str) -> PathBuf {
    format!("libraries/net/neoforged/minecraft-client-patched/{version}/minecraft-client-patched-{version}.jar").into()
}

pub(crate) fn patch(
    version: &str,
    cache: &Path,
    java: &Path,
    installer: &mut ZipArchive<impl Read + Seek>,
    tool: &Path,
    client: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    Job::new(cancel)
        .install(&cache.join(patched(version)), java, installer, tool, client)
        .map_err(|e| e.to_string())
}

pub(crate) struct Job<'a> {
    cancel: &'a AtomicBool,
    deadline: Instant,
}

fn file_size(path: &Path) -> io::Result<Option<u64>> {
    match checked_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
        Ok(_) => Err(io::Error::other("Not a regular client cache file")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) fn java_command(java: &Path, work: &Path) -> io::Result<Command> {
    let mut cmd = Command::new(path::absolute(java)?);
    cmd.current_dir(work)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_clear();
    for key in ["SystemRoot", "LANG", "LC_ALL", "LC_CTYPE"] {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
    for key in ["HOME", "TMPDIR", "TEMP", "TMP"] {
        cmd.env(key, work);
    }
    for key in ["user.home", "java.io.tmpdir"] {
        let mut property = OsString::from(format!("-D{key}="));
        property.push(work);
        cmd.arg(property);
    }
    Ok(cmd)
}

impl<'a> Job<'a> {
    pub(crate) fn new(cancel: &'a AtomicBool) -> Self {
        Self {
            cancel,
            deadline: Instant::now() + Duration::from_secs(300),
        }
    }

    pub(crate) fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(io::Error::other("Cancelled"));
        }
        if Instant::now() >= self.deadline {
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                "Client patch timed out",
            ));
        }
        Ok(())
    }

    pub(crate) fn lock(&self, path: &Path) -> io::Result<File> {
        // Check existing parents before creating any missing cache directories.
        file_size(path)?;
        fs::create_dir_all(path.parent().unwrap())?;
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        loop {
            self.check()?;
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) => thread::sleep(POLL),
                Err(TryLockError::Error(e)) => return Err(e),
            }
        }
    }

    pub(crate) fn copy(&self, mut input: impl Read, mut output: impl Write) -> io::Result<u64> {
        let mut buffer = [0; 64 * 1024];
        let mut total = 0;
        loop {
            self.check()?;
            let n = input.read(&mut buffer)?;
            if n == 0 {
                return Ok(total);
            }
            output.write_all(&buffer[..n])?;
            total += n as u64;
        }
    }

    fn digest(&self, path: &Path) -> io::Result<String> {
        let mut hash = Sha256::new();
        let size = self.copy(File::open(path)?.take(MAX_JAR + 1), &mut hash)?;
        if !(1..=MAX_JAR).contains(&size) {
            return Err(io::Error::other("Invalid patched client size"));
        }
        Ok(format!("{:x}", hash.finalize()))
    }

    pub(crate) fn extract(
        &self,
        archive: &mut ZipArchive<impl Read + Seek>,
        dest: &Path,
    ) -> io::Result<()> {
        let entry = archive.by_name("data/client.lzma")?;
        let size = entry.size();
        if !entry.is_file()
            || !(1..=64 * 1024 * 1024).contains(&size)
            || self.copy(entry.take(size + 1), File::create_new(dest)?)? != size
        {
            return Err(io::Error::other("Invalid client patch"));
        }
        Ok(())
    }

    pub(crate) fn wait(&self, child: &mut Child) -> io::Result<()> {
        let error = loop {
            if let Err(e) = self.check() {
                break e;
            }
            match child.try_wait() {
                Ok(None) => thread::sleep(POLL),
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => {
                    return Err(io::Error::other(format!(
                        "Client processor failed: {status}"
                    )));
                }
                Err(e) => break e,
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        Err(error)
    }

    fn install(
        &self,
        target: &Path,
        java: &Path,
        installer: &mut ZipArchive<impl Read + Seek>,
        tool: &Path,
        client: &Path,
    ) -> io::Result<PathBuf> {
        self.check()?;
        let target = path::absolute(target)?;
        let _lock = self.lock(&target.with_extension("jar.lock"))?;
        let stamp = target.with_extension("jar.sha256");
        let size = file_size(&target)?;
        if file_size(&stamp)? == Some(64)
            && matches!(size, Some(1..=MAX_JAR))
            && fs::read(&stamp)? == self.digest(&target)?.as_bytes()
        {
            return Ok(target);
        }

        let temp = tempfile::tempdir_in(target.parent().unwrap())?;
        let work = temp.path();
        let patches = work.join("client.lzma");
        let output = work.join("patched.jar");
        let libraries = work.join("libraries/");
        self.extract(installer, &patches)?;
        fs::create_dir(&libraries)?;

        let mut cmd = java_command(java, work)?;
        cmd.arg("-jar")
            .arg(path::absolute(tool)?)
            .args(["--task", "PROCESS_MINECRAFT_JAR", "--no-mod-manifest"])
            .arg("--input")
            .arg(path::absolute(client)?)
            .arg("--output")
            .arg(&output)
            .arg("--extract-libraries-to")
            .arg(libraries)
            .arg("--apply-patches")
            .arg(patches);
        self.check()?;
        self.wait(&mut cmd.spawn()?)?;

        if !matches!(file_size(&output)?, Some(1..=MAX_JAR))
            || ZipArchive::new(BufReader::new(File::open(&output)?))?.is_empty()
        {
            return Err(io::Error::other("Invalid patched client JAR"));
        }
        let digest = work.join("patched.jar.sha256");
        fs::write(&digest, self.digest(&output)?)?;
        self.check()?;
        // Commit the JAR last. An interrupted pair is a cache miss under the same lock.
        fs::rename(digest, stamp)?;
        fs::rename(output, &target)?;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn archive(path: &Path) -> ZipArchive<File> {
        ZipArchive::new(File::open(path).unwrap()).unwrap()
    }

    fn jar(path: &Path, entry: &str, data: &[u8]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        zip.start_file(entry, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn cancelled_before_install_does_not_touch_the_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("cache");
        let p = tmp.path();
        let installer = p.join("installer.jar");
        jar(&installer, "data/client.lzma", b"patch");
        let error = patch(
            crate::neo::VERSION,
            &cache,
            p,
            &mut archive(&installer),
            p,
            p,
            &AtomicBool::new(true),
        )
        .unwrap_err();
        assert_eq!(error, "Cancelled");
        assert!(!cache.exists());
    }

    #[test]
    fn missing_client_patch_never_extracts_another_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let installer = tmp.path().join("installer.jar");
        let dest = tmp.path().join("client.lzma");
        jar(&installer, "data/server.lzma", b"wrong side");
        let job = Job {
            cancel: &AtomicBool::new(false),
            deadline: Instant::now() + Duration::from_secs(30),
        };
        assert!(job.extract(&mut archive(&installer), &dest).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn cached_jar_requires_its_matching_digest() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path();
        let target = cache.join(patched(crate::neo::VERSION));
        let stamp = target.with_extension("jar.sha256");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        jar(&target, "net/minecraft/client/main/Main.class", b"client");
        let bytes = fs::read(&target).unwrap();
        let missing = cache.join("missing");
        let cancel = AtomicBool::new(false);
        let run = |version| {
            patch(
                version,
                cache,
                &missing,
                &mut archive(&target),
                &missing,
                &missing,
                &cancel,
            )
        };
        assert!(run(crate::neo::VERSION).is_err());
        fs::write(&stamp, [b'0'; 64]).unwrap();
        assert!(run(crate::neo::VERSION).is_err());
        fs::write(stamp, format!("{:x}", Sha256::digest(&bytes))).unwrap();
        assert_eq!(run(crate::neo::VERSION).unwrap(), target);
        assert!(run("26.3.0.118").is_err());
        assert_eq!(fs::read(target).unwrap(), bytes);
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_installs_share_one_processor_and_repair_same_size_corruption() {
        use std::{os::unix::fs::PermissionsExt, sync::Barrier};

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cache = root.join("runtime cache");
        let installer = root.join("installer.jar");
        let client = root.join("vanilla client.jar");
        let tool = root.join("tool.jar");
        let java = root.join("java");
        jar(&installer, "data/client.lzma", b"client patch");
        jar(&client, "net/minecraft/client/main/Main.class", b"client");
        fs::write(&tool, "fatjar").unwrap();
        fs::write(
            &java,
            r#"#!/bin/sh
set -eu
[ "$HOME" -ef . ] && [ "$TMPDIR" -ef . ] || exit 1
[ -z "${JAVA_TOOL_OPTIONS+x}${_JAVA_OPTIONS+x}${JDK_JAVA_OPTIONS+x}" ]
[ "$1" = "-Duser.home=$HOME" ]
[ "$2" = "-Djava.io.tmpdir=$TMPDIR" ]
[ "$3" = -jar ]
[ "$(cat "$4")" = fatjar ]
shift 4
[ "$#" = 11 ]
[ "$1 $2 $3 $4" = '--task PROCESS_MINECRAFT_JAR --no-mod-manifest --input' ]
[ "$6 $8 ${10}" = '--output --extract-libraries-to --apply-patches' ]
[ "$9" -ef libraries ]
[ "$(cat "${11}")" = 'client patch' ]
cp "$5" "$7"
mkdir "$5.ran"
"#,
        )
        .unwrap();
        fs::set_permissions(&java, fs::Permissions::from_mode(0o700)).unwrap();
        let cancel = AtomicBool::new(false);
        let run = || {
            patch(
                "26.4.1.7-beta",
                &cache,
                &java,
                &mut archive(&installer),
                &tool,
                &client,
                &cancel,
            )
            .unwrap()
        };
        let start = Barrier::new(2);
        let target = thread::scope(|scope| {
            let other = scope.spawn(|| {
                start.wait();
                run()
            });
            start.wait();
            let target = run();
            assert_eq!(other.join().unwrap(), target);
            target
        });
        assert_eq!(target, cache.join("libraries/net/neoforged/minecraft-client-patched/26.4.1.7-beta/minecraft-client-patched-26.4.1.7-beta.jar"));
        let expected = fs::read(&client).unwrap();
        assert_eq!(fs::read(&target).unwrap(), expected);
        let old = root.join("old.jar");
        fs::hard_link(&target, &old).unwrap();
        let mut damaged = expected.clone();
        damaged[0] ^= 1;
        fs::write(&old, &damaged).unwrap();
        // The second invocation writes an output but fails before exiting successfully.
        assert!(
            patch(
                "26.4.1.7-beta",
                &cache,
                &java,
                &mut archive(&installer),
                &tool,
                &client,
                &cancel
            )
            .is_err()
        );
        assert_eq!(fs::read(&target).unwrap(), damaged);
        fs::remove_dir(client.with_extension("jar.ran")).unwrap();
        assert_eq!(run(), target);
        assert_eq!(fs::read(&target).unwrap(), expected);
        assert_eq!(fs::read(old).unwrap(), damaged);
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_and_timeout_stop_the_running_processor() {
        for cancelled in [true, false] {
            let cancel = AtomicBool::new(cancelled);
            let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
            let job = Job {
                cancel: &cancel,
                deadline: Instant::now(),
            };
            let error = job.wait(&mut child).unwrap_err();
            if cancelled {
                assert_eq!(error.to_string(), "Cancelled");
            } else {
                assert_eq!(error.kind(), ErrorKind::TimedOut);
            }
            assert!(!child.try_wait().unwrap().unwrap().success());
        }
    }
}
