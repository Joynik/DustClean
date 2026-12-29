use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{ErrorKind, Read},
    os::fd::AsRawFd,
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileId(u64, u64, i64, i64);

impl FileId {
    fn from_metadata(m: &fs::Metadata) -> Self {
        Self(m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
    }
    fn key(self) -> String {
        format!("{:x}.{:x}.{:x}.{:x}", self.0, self.1, self.2, self.3)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binary {
    pub path: PathBuf,
    identity: FileId,
    launcher: Option<(PathBuf, String)>,
}
const PATH: &str = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";
impl Binary {
    pub(super) fn directories() -> Vec<PathBuf> {
        #[cfg(feature = "driver")]
        if let Some(dir) = std::env::var_os("DUSTCLEAN_CONFIG_DIR") {
            return vec![PathBuf::from(dir).join("bin")];
        }
        let Some(home) = std::env::home_dir() else {
            return vec![];
        };
        let dirs = PATH.split(':').map(PathBuf::from).chain(
            [".cargo/bin", ".bun/bin", ".local/bin", ".pub-cache/bin"].map(|p| home.join(p)),
        );
        dirs.collect()
    }
    pub fn find(name: &str) -> Option<Self> {
        Self::directories()
            .into_iter()
            .find_map(|d| Self::open(d.join(name)).ok())
    }
    pub(super) fn same_file(&self, other: &Self) -> bool {
        self.identity == other.identity
    }
    fn trusted(path: &Path) -> Result<fs::Metadata> {
        let actual = path.canonicalize()?;
        for ancestor in actual.ancestors().chain(path.ancestors()) {
            let m = fs::metadata(ancestor)?;
            // Only system and current-user installations. Refuse world-writable paths.
            ensure!(
                (m.uid() == 0 || m.uid() == unsafe { libc::geteuid() })
                    && (m.mode() & 2 == 0 || m.is_dir() && m.mode() & 0o1000 != 0),
                "Untrusted executable"
            );
        }
        Ok(fs::metadata(path)?)
    }
    pub fn open(path: PathBuf) -> Result<Self> {
        let m = Self::trusted(&path)?;
        ensure!(m.is_file() && m.mode() & 0o111 != 0, "Not executable");
        Ok(Self {
            path,
            identity: FileId::from_metadata(&m),
            launcher: None,
        })
    }
    pub(super) fn with_launcher(mut self, jar: PathBuf) -> Result<Self> {
        let metadata = Self::trusted(&jar)?;
        ensure!(
            metadata.is_file()
                && jar.canonicalize()? == jar
                && self.path.canonicalize()? == self.path,
            "Invalid Gradle installation"
        );
        let key = format!(
            "{}#{}:{}",
            self.path.display(),
            self.identity.key(),
            FileId::from_metadata(&metadata).key()
        );
        self.launcher = Some((jar, key));
        Ok(self)
    }
    // Only compare this value with a fresh discovery. Never open it as a path.
    pub(super) fn gradle_selection(&self) -> Option<&str> {
        self.launcher.as_ref().map(|(_, key)| key.as_str())
    }
    pub(super) fn verify(&self) -> Result<()> {
        let mut current = Self::open(self.path.clone())?;
        if let Some((jar, _)) = &self.launcher {
            current = current.with_launcher(jar.clone())?;
        }
        ensure!(*self == current, "Executable changed");
        Ok(())
    }
    pub fn probe(&self, args: &[&str]) -> Result<String> {
        self.read(
            &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            Path::new("/"),
            None,
            12,
        )
    }
    pub fn read(&self, args: &[String], cwd: &Path, age: Option<u32>, secs: u64) -> Result<String> {
        let (ok, output) = self.execute(args, cwd, age, secs)?;
        ensure!(ok, "{output}");
        Ok(output)
    }
    pub fn execute(
        &self,
        args: &[String],
        cwd: &Path,
        age: Option<u32>,
        secs: u64,
    ) -> Result<(bool, String)> {
        self.verify()?;
        let mut cmd = Command::new(&self.path);
        let bin = self.path.parent().context("Missing executable directory")?;
        cmd.args(args)
            .env_clear()
            .current_dir(cwd)
            .env("HOME", std::env::home_dir().context("Home unavailable")?)
            .env("PATH", format!("{}:{PATH}", bin.display()))
            .env("LC_ALL", "C")
            .env("NO_COLOR", "1")
            .env("HOMEBREW_NO_AUTO_UPDATE", "1")
            .env("FLUTTER_SUPPRESS_ANALYTICS", "true")
            .env("CI", "true")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        if let Some(days) = age {
            cmd.env("MISE_CACHE_PRUNE_AGE", format!("{days}d"));
        }
        let mut child = cmd.spawn()?;
        let start = Instant::now();
        let run = (|| -> Result<_> {
            let mut stdout = child.stdout.take().context("Missing stdout")?;
            let mut stderr = child.stderr.take().context("Missing stderr")?;
            for fd in [stdout.as_raw_fd(), stderr.as_raw_fd()] {
                // Both pipes are owned here. Nonblocking reads prevent a descendant
                // inheriting a pipe from keeping the worker alive after exit.
                if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
                    return Err(std::io::Error::last_os_error().into());
                }
            }
            let mut out = vec![];
            let mut err = vec![];
            loop {
                let status = child.try_wait()?;
                drain(&mut stdout, &mut out)?;
                drain(&mut stderr, &mut err)?;
                if let Some(status) = status {
                    let mut text = String::from_utf8_lossy(&out).into_owned();
                    if !err.is_empty() {
                        text.push('\n');
                        text.push_str(&String::from_utf8_lossy(&err))
                    }
                    return Ok((status.success(), redact(&text)));
                }
                if start.elapsed() >= Duration::from_secs(secs) {
                    bail!("Command timed out")
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        })();
        if run.is_err() {
            // The child is leader of a private process group. Reap it even on timeout.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            child.wait()?;
        }
        run
    }
}
fn drain(pipe: &mut impl Read, bytes: &mut Vec<u8>) -> Result<()> {
    let mut buffer = [0; 8192];
    for _ in 0..32 {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(131072usize.saturating_sub(bytes.len()));
                bytes.extend_from_slice(&buffer[..take]);
                if take < n && bytes.len() == 131072 {
                    bytes.extend_from_slice(b"\n[...]")
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
fn redact(text: &str) -> String {
    text.lines()
        .map(|line| {
            let lower = line.to_lowercase();
            if [
                "password",
                "token=",
                "_token",
                "authorization:",
                "bearer ",
                "secret=",
                "api_key",
                "ghp_",
                "github_pat_",
            ]
            .iter()
            .any(|part| lower.contains(part))
                || lower.contains("://") && lower.contains('@')
            {
                "[redacted]"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
