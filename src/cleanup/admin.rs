//! One authorization per cleanup. No file names, user input, credentials or tool
//! commands cross the shell boundary. The mover only accepts checked renames.
use super::*;
use std::{
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
    },
    process::{Child, Command, Stdio},
    time::Duration,
};

const IMAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dustclean-mover"));

// Copy into a root-owned private directory and verify the exact build before
// execution. The source lives in a writable location and is never executed.
fn launch_command(dir: &Path) -> Result<String> {
    let path = dir.to_str().context("Invalid helper directory")?;
    ensure!(
        dir.parent() == Some(Path::new("/private/tmp"))
            && dir.file_name().is_some_and(|s| s
                .as_bytes()
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || *c == b'.')),
        "Invalid helper directory"
    );
    let digest = env!("DUSTCLEAN_MOVER_SHA256");
    let pid = std::process::id();
    Ok(format!(
        r#"set -eu
umask 077
cd /
work=$(/usr/bin/mktemp -d /private/var/tmp/dustclean.XXXXXXXX)
trap '/bin/rm -f "$work/mover"; /bin/rmdir "$work"' EXIT
/bin/dd if='{path}/image' of="$work/mover" bs=65536 count={blocks} 2>/dev/null
sum=$(/usr/bin/env -i PATH=/usr/bin:/bin /usr/bin/shasum -a 256 < "$work/mover")
[ "${{sum%% *}}" = '{digest}' ]
/bin/chmod 500 "$work/mover"
/usr/bin/env -i PATH=/usr/bin:/bin "$work/mover" '{path}/socket' {pid}"#,
        blocks = IMAGE.len().div_ceil(65536)
    ))
}

const PROMPT: &str = r#"on run argv
    do shell script (item 1 of argv) with administrator privileges with prompt (item 2 of argv)
end run"#;

pub(super) struct Session {
    socket: UnixStream,
    child: Child,
}

fn prepare() -> Result<(tempfile::TempDir, UnixListener)> {
    let dir = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in("/private/tmp")?;
    let listener = UnixListener::bind(dir.path().join("socket"))?;
    listener.set_nonblocking(true)?;
    std::fs::write(dir.path().join("image"), IMAGE)?;
    Ok((dir, listener))
}

impl Session {
    pub(super) fn open(control: &Control, prompt: &str) -> Result<Self> {
        let (dir, listener) = prepare()?;
        let child = Command::new("/usr/bin/osascript")
            .args(["-e", PROMPT, &launch_command(dir.path())?, prompt])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Self::accept(listener, child, control, 0)
    }

    fn accept(
        listener: UnixListener,
        mut child: Child,
        control: &Control,
        uid: u32,
    ) -> Result<Self> {
        let start = Instant::now();
        let mut receive = || -> Result<UnixStream> {
            loop {
                ensure!(
                    !control.stopped() && start.elapsed() < Duration::from_secs(180),
                    "Authorization cancelled"
                );
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let (mut user, mut group) = (0, 0);
                        // SAFETY: socket is live, and both output pointers are valid.
                        let ok =
                            unsafe { libc::getpeereid(socket.as_raw_fd(), &mut user, &mut group) };
                        ensure!(ok == 0 && user == uid, "Unexpected file mover");
                        socket.set_nonblocking(false)?;
                        socket.set_read_timeout(Some(Duration::from_secs(30)))?;
                        socket.set_write_timeout(Some(Duration::from_secs(30)))?;
                        response(&mut socket)?;
                        return Ok(socket);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        ensure!(
                            child.try_wait()?.is_none(),
                            "Authorization unavailable or cancelled"
                        );
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        };
        match receive() {
            Ok(socket) => Ok(Self { socket, child }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }

    pub(super) fn stage(
        &mut self,
        path: &Path,
        stamp: Stamp,
        directory: &Path,
        container: &Stat,
    ) -> Result<()> {
        let parent = path.parent().context("Missing parent")?;
        let name = path.file_name().context("Missing name")?;
        let mut request = Vec::new();
        for field in [
            stamp.device as u64,
            stamp.parent,
            container.st_ino,
            stamp.inode,
        ] {
            request.extend(field.to_ne_bytes());
        }
        for field in [parent.as_os_str(), directory.as_os_str(), name] {
            let bytes = field.as_bytes();
            request.extend(u32::try_from(bytes.len())?.to_ne_bytes());
            request.extend(bytes);
        }
        self.exchange(&request)
    }

    pub(super) fn finish(&mut self, committed: bool) -> Result<()> {
        self.exchange(&[u8::from(committed)])
    }

    fn exchange(&mut self, request: &[u8]) -> Result<()> {
        // A transport failure leaves the commit state unknown. Disconnect to
        // trigger recovery instead of interpreting a late reply as a new one.
        let mut reply = [0; 4];
        if let Err(e) = self
            .socket
            .write_all(request)
            .and_then(|()| self.socket.read_exact(&mut reply))
        {
            let _ = self.socket.shutdown(std::net::Shutdown::Both);
            return Err(e.into());
        }
        status(reply)
    }
}

fn response(socket: &mut UnixStream) -> Result<()> {
    let mut bytes = [0; 4];
    socket.read_exact(&mut bytes)?;
    status(bytes)
}

fn status(bytes: [u8; 4]) -> Result<()> {
    match i32::from_ne_bytes(bytes) {
        0 => Ok(()),
        errno => Err(std::io::Error::from_raw_os_error(errno).into()),
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
        let _ = self.child.wait();
    }
}

// The original user must own the staging directory so Foundation uses that
// user's Trash. Prefer the local temporary directory, then a writable ancestor
// of the same volume. Never copy a reviewed object across file systems.
pub(super) fn create_stage(
    base: &Path,
    token: &str,
    device: i32,
) -> Result<(std::os::fd::OwnedFd, PathBuf)> {
    for dir in std::iter::once(Path::new("/private/tmp")).chain(base.ancestors()) {
        let Ok(parent) = fs::open(
            dir,
            (DIR - OFlags::NOFOLLOW) | OFlags::NOFOLLOW_ANY,
            Mode::empty(),
        ) else {
            continue;
        };
        if fs::fstat(&parent)?.st_dev == device && fs::mkdirat(&parent, token, Mode::RWXU).is_ok() {
            return Ok((parent, dir.to_owned()));
        }
    }
    anyhow::bail!("No writable staging directory on this volume")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::Entry;
    use std::{cell::Cell, fs as files, os::unix::fs::MetadataExt, thread};

    // Exercise the exact embedded mover, hash check and socket protocol as a
    // normal user. Tests must never display a real authorization sheet.
    fn unprivileged(control: &Control) -> Result<Session> {
        let (dir, listener) = prepare()?;
        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg(launch_command(dir.path())?)
            .stdin(Stdio::null())
            .spawn()?;
        Session::accept(listener, child, control, dir.path().metadata()?.uid())
    }

    struct TestTrash {
        folder: PathBuf,
        fail_staged: bool,
    }
    impl Platform for TestTrash {
        fn volume(&self, _: &Path) -> Result<Volume> {
            Ok(Volume {
                uuid: "local".into(),
                name: "Test".into(),
                external: false,
            })
        }
        fn trash(&self, path: &Path) -> Result<()> {
            if self.fail_staged
                || path.parent().unwrap().parent() != Some(Path::new("/private/tmp"))
            {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
            }
            files::rename(path, self.folder.join(path.file_name().unwrap()))?;
            Ok(())
        }
    }

    fn fixture() -> (tempfile::TempDir, PathBuf, TestTrash, Plan) {
        let dir = tempfile::tempdir_in("/private/tmp").unwrap();
        let root = dir.path().join("selected");
        let trash = TestTrash {
            folder: dir.path().join("trash"),
            fail_staged: false,
        };
        files::create_dir(&root).unwrap();
        files::create_dir(&trash.folder).unwrap();
        for name in ["one", "two '$()\n"] {
            files::write(root.join(name), name).unwrap();
        }
        let profile = dir.path().join("profile");
        let entry = Entry::new(1, root.clone(), &profile).unwrap();
        let config = Config {
            entries: vec![entry],
            ..Default::default()
        };
        let plan = Plan::prepare(&config, &profile, &[1].into(), &trash).unwrap();
        (dir, root, trash, plan)
    }

    fn with_prompt<T>(control: &Control, stop: bool, run: impl FnOnce() -> T) -> T {
        thread::scope(|scope| {
            scope.spawn(|| {
                let start = Instant::now();
                while !control.awaiting_permission() {
                    if start.elapsed() > Duration::from_secs(5) {
                        control.stop();
                        panic!("permission prompt did not appear");
                    }
                    thread::yield_now();
                }
                if stop {
                    control.stop()
                } else {
                    control.answer_permission(true)
                }
            });
            run()
        })
    }

    #[test]
    fn one_confirmation_retries_denied_rows_in_the_callers_trash() {
        let (_dir, root, trash, plan) = fixture();
        let control = Control::default();
        let calls = Cell::new(0);
        let (summary, retry) = with_prompt(&control, false, || {
            plan.execute(
                &trash,
                &control,
                true,
                Some(&|| {
                    calls.set(calls.get() + 1);
                    unprivileged(&control)
                }),
            )
        });
        assert_eq!(calls.get(), 1);
        assert_eq!(summary.trash_count, 2, "{:?}", summary.errors);
        assert_eq!((summary.deleted, summary.failed, retry.count()), (0, 0, 0));
        assert!(root.is_dir());
        assert_eq!(files::read_dir(&trash.folder).unwrap().count(), 2);
    }

    #[test]
    fn permanent_removal_retries_a_read_only_parent_after_consent() {
        let (_dir, root, trash, mut plan) = fixture();
        for row in &mut plan.rows {
            row.permanent = true;
        }
        let control = Control::default();
        let original = root.metadata().unwrap().permissions();
        files::set_permissions(&root, files::Permissions::from_mode(0o555)).unwrap();
        let (summary, retry) = with_prompt(&control, false, || {
            plan.execute(
                &trash,
                &control,
                true,
                Some(&|| {
                    // Grant write access only to this fixture in place of elevating the helper.
                    files::set_permissions(&root, original.clone())?;
                    unprivileged(&control)
                }),
            )
        });
        files::set_permissions(&root, original).unwrap();
        assert_eq!(summary.delete_count, 2, "{:?}", summary.errors);
        assert_eq!(
            (summary.trash_count, summary.failed, retry.count()),
            (0, 0, 0)
        );
        assert_eq!(files::read_dir(root).unwrap().count(), 0);
        assert_eq!(files::read_dir(trash.folder).unwrap().count(), 0);
    }

    #[test]
    fn denied_trash_after_consent_restores_original_files() {
        let (_dir, root, mut trash, plan) = fixture();
        trash.fail_staged = true;
        let control = Control::default();
        let (summary, retry) = with_prompt(&control, false, || {
            plan.execute(&trash, &control, true, Some(&|| unprivileged(&control)))
        });
        assert_eq!(
            (summary.failed, retry.count(), summary.delete_count),
            (2, 2, 0)
        );
        assert_eq!(summary.errors.len(), 2, "{:?}", summary.errors);
        assert!(
            summary
                .errors
                .iter()
                .all(|s| s.contains("permission denied")),
            "{:?}",
            summary.errors
        );
        assert_eq!(files::read_to_string(root.join("one")).unwrap(), "one");
        assert_eq!(files::read_dir(root).unwrap().count(), 2);
    }

    #[test]
    fn changed_target_and_unchecked_sibling_survive_the_prompt() {
        let (_dir, root, trash, mut plan) = fixture();
        plan.check(1, false, false);
        let control = Control::default();
        let (summary, _) = with_prompt(&control, false, || {
            plan.execute(
                &trash,
                &control,
                true,
                Some(&|| {
                    files::write(root.join("one"), "changed during prompt")?;
                    unprivileged(&control)
                }),
            )
        });
        assert_eq!(
            (summary.skipped, summary.processed, summary.failed),
            (1, 1, 0)
        );
        assert_eq!(files::read_dir(root).unwrap().count(), 2);
    }

    #[test]
    fn cancelling_system_authorization_keeps_processing_without_another_prompt() {
        let (_dir, root, trash, plan) = fixture();
        let control = Control::default();
        let calls = Cell::new(0);
        let (summary, retry) = with_prompt(&control, false, || {
            plan.execute(
                &trash,
                &control,
                true,
                Some(&|| {
                    calls.set(calls.get() + 1);
                    anyhow::bail!("Authorization cancelled")
                }),
            )
        });
        assert_eq!(calls.get(), 1);
        assert_eq!(
            (summary.failed, summary.processed, retry.count()),
            (2, 2, 2)
        );
        assert!(retry.permission_denied);
        assert_eq!(files::read_dir(root).unwrap().count(), 2);
    }

    #[test]
    fn stop_while_waiting_does_not_launch_the_helper() {
        let (_dir, root, trash, plan) = fixture();
        let control = Control::default();
        let (summary, _) = with_prompt(&control, true, || {
            plan.execute(
                &trash,
                &control,
                true,
                Some(&|| panic!("unexpected authorization")),
            )
        });
        assert!(summary.stopped);
        assert!(!control.awaiting_permission());
        assert_eq!(files::read_dir(root).unwrap().count(), 2);
    }
}
