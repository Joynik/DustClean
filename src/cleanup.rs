mod additions;
mod admin;
mod links;
use crate::{
    folders::{inspect, inventory::resolve, scan, validate_root},
    history::{Skip, Summary},
    platform::{Platform, Volume},
    storage::{Config, Revision, Store},
};
use anyhow::{Context, Result, ensure};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, Stat};
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Instant,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stamp {
    device: i32,
    inode: u64,
    parent: u64,
    birth: (i64, i64),
    modified: (i64, i64),
    changed: (i64, i64),
    mode: u16,
    links: u16,
    size: i64,
    flags: u32,
}
impl Stamp {
    pub(crate) fn new(s: &Stat, p: &Stat) -> Self {
        Self {
            device: s.st_dev,
            inode: s.st_ino,
            parent: p.st_ino,
            birth: (s.st_birthtime, s.st_birthtime_nsec),
            modified: (s.st_mtime, s.st_mtime_nsec),
            changed: (s.st_ctime, s.st_ctime_nsec),
            mode: s.st_mode,
            links: if FileType::from_raw_mode(s.st_mode) == FileType::RegularFile {
                s.st_nlink
            } else {
                0
            },
            size: s.st_size,
            flags: s.st_flags,
        }
    }
    fn matches(self, mut now: Self, child_removed: bool, renamed: bool) -> bool {
        if renamed {
            now.changed = self.changed;
            now.parent = self.parent;
        }
        if child_removed && FileType::from_raw_mode(self.mode) == FileType::Directory {
            now.modified = self.modified;
            now.changed = self.changed;
            now.size = self.size;
        }
        now == self
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub id: u64,
    pub path: PathBuf,
    pub relative: PathBuf,
    pub directory: bool,
    pub eligible: bool,
    pub checked: bool,
    pub size: u64,
    stamp: Stamp,
    root: Arc<PathBuf>,
    identity: (i32, u64),
    volume: Option<Arc<Volume>>,
    permanent: bool,
}
impl Row {
    pub fn permanent(&self) -> bool {
        self.permanent
    }
    pub fn external(&self) -> Option<&str> {
        self.volume
            .as_ref()
            .filter(|v| v.external)
            .map(|v| v.name.as_str())
    }
    pub fn available(&self) -> bool {
        self.volume.is_some()
    }
}

#[derive(Default, Debug)]
pub struct Selection {
    pub trash_bytes: u64,
    pub delete_bytes: u64,
    pub kept_bytes: u64,
    pub trash_count: usize,
    pub delete_count: usize,
    pub drives: BTreeSet<String>,
}

#[derive(Default, Debug)]
pub struct Plan {
    pub rows: Vec<Row>,
    pub warnings: Vec<String>,
    pub incomplete: usize,
    unreadable: Vec<PathBuf>,
    folders: Vec<additions::Scope>,
    kept: HashSet<PathBuf>,
    unknown_drives: Vec<PathBuf>,
    dir: PathBuf,
    targets: Vec<String>,
    revision: Revision,
    pub permission_denied: bool,
}
impl Plan {
    pub fn prepare(
        config: &Config,
        dir: &Path,
        selected: &HashSet<u64>,
        platform: &impl Platform,
    ) -> Result<Self> {
        config.validate(dir)?;
        let mut seen = HashSet::new();
        for e in &config.entries {
            if let Ok((_, key)) = inspect(&e.path) {
                ensure!(seen.insert(key), "Duplicate of {}", e.name);
            }
        }
        let mut plan = Self {
            dir: dir.to_owned(),
            revision: Revision::read(dir)?,
            ..Self::default()
        };
        for e in config.entries.iter().filter(|e| selected.contains(&e.id)) {
            plan.targets.push(e.name.clone());
            let root = Arc::new(e.path.clone());
            let Ok((_, identity)) = inspect(&root) else {
                plan.incomplete += 1;
                plan.unreadable.push(e.path.clone());
                continue;
            };
            let volume = platform
                .volume(&root)
                .ok()
                .filter(|v| e.volume.as_ref().is_none_or(|uuid| *uuid == v.uuid))
                .map(Arc::new);
            if volume.is_none() {
                plan.warnings.push(e.name.clone());
                plan.unknown_drives.push(e.path.clone());
            }
            let Ok(i) = scan(e, &config.exclusions, dir, true) else {
                plan.incomplete += 1;
                plan.unreadable.push(e.path.clone());
                continue;
            };
            if !inspect(&root).is_ok_and(|(_, current)| current == identity) {
                plan.incomplete += 1;
                plan.unreadable.push(e.path.clone());
                continue;
            }
            plan.incomplete += i.incomplete;
            plan.unreadable.extend(i.unreadable);
            let scope = additions::Scope {
                id: e.id,
                root,
                identity,
                permanent: config.permanent || volume.as_ref().is_some_and(|v| v.external),
                volume,
            };
            plan.rows
                .extend(i.items.into_iter().map(|item| scope.row(item, e.directory)));
            if e.directory && scope.volume.is_some() {
                plan.folders.push(scope);
            }
        }
        plan.rows.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(plan)
    }
    /// Bind an authorized narrowing edit or local consent to the same frozen rows.
    pub fn bind(&mut self, store: &Store) -> Result<()> {
        ensure!(store.dir == self.dir, "Settings location changed");
        self.revision = store.revision()?;
        Ok(())
    }
    pub fn check(&mut self, index: usize, value: bool, exclude: bool) {
        let path = self.rows[index].path.clone();
        if value {
            self.kept.retain(|p| !p.starts_with(&path));
        } else {
            self.kept.insert(path.clone());
        }
        for row in &mut self.rows {
            if row.eligible
                && (row.path.starts_with(&path) || (!value && path.starts_with(&row.path)))
            {
                row.eligible &= !exclude;
                row.checked = value && row.eligible && row.available();
            }
        }
    }
    pub fn selection(&self) -> Selection {
        let mut selection = Selection::default();
        for row in &self.rows {
            if !row.checked {
                selection.kept_bytes += row.size;
                continue;
            }
            if row.permanent {
                selection.delete_count += 1;
                selection.delete_bytes += row.size;
            } else {
                selection.trash_count += 1;
                selection.trash_bytes += row.size;
            }
            if let Some(name) = row.external()
                && !selection.drives.contains(name)
            {
                selection.drives.insert(name.to_owned());
            }
        }
        selection
    }
    pub fn totals(&self) -> (u64, u64) {
        let s = self.selection();
        (s.trash_bytes, s.delete_bytes)
    }
    pub fn drives(&self) -> BTreeSet<&str> {
        self.rows
            .iter()
            .filter(|r| r.checked)
            .filter_map(Row::external)
            .collect()
    }
    pub fn count(&self) -> usize {
        self.rows.iter().filter(|r| r.checked).count()
    }
    pub fn run(self, platform: &impl Platform, control: &Control, notice: bool) -> (Summary, Self) {
        self.execute(platform, control, notice, None)
    }

    pub fn run_interactive(
        self,
        platform: &impl Platform,
        control: &Control,
        prompt: &'static str,
    ) -> (Summary, Self) {
        self.execute(
            platform,
            control,
            true,
            Some(&|| admin::Session::open(control, prompt)),
        )
    }

    fn execute(
        mut self,
        platform: &impl Platform,
        control: &Control,
        notice: bool,
        mut authorize: Option<&dyn Fn() -> Result<admin::Session>>,
    ) -> (Summary, Self) {
        let mut session = None;
        self.permission_denied = false;
        let started = Instant::now();
        let mut result = Summary::start(std::mem::take(&mut self.targets), false);
        for path in self.unreadable.drain(..) {
            result.skip(Skip::Scan, &path);
        }
        for path in self.unknown_drives.drain(..) {
            result.skip(Skip::Drive, &path);
        }
        self.warnings.clear();
        self.kept.clear();
        self.folders.clear();
        let mut links = links::Links::default();
        self.incomplete = 0;
        let mut changed = HashSet::new();
        let mut failures = vec![];
        // Reverse path order visits every descendant before its parent.
        for mut row in self
            .rows
            .into_iter()
            .rev()
            .filter(|r| r.checked && r.eligible)
        {
            if control.stopped() {
                result.stopped = true;
                break;
            }
            control.start(&row.path.display().to_string());
            let touched = changed.contains(&row.path);
            links.apply(&mut row.stamp);
            let mut outcome = if !self.revision.current(&self.dir) {
                Ok(Some(Skip::Settings))
            } else if row.external().is_some() && !notice {
                Ok(Some(Skip::Drive))
            } else {
                remove(
                    &mut row,
                    &self.dir,
                    platform,
                    touched,
                    &mut result,
                    &mut links,
                    None,
                )
            };
            if outcome.as_ref().is_err_and(access_denied) {
                if let Some(open) = authorize.take()
                    && control.ask_permission()
                    && !control.stopped()
                {
                    match open() {
                        Ok(worker) => session = Some(worker),
                        Err(e) => result.error(e.to_string()),
                    }
                }
                if control.stopped() {
                    result.stopped = true;
                    break;
                }
                // The immutable plan may have gone stale during the system prompt.
                if let Some(worker) = &mut session {
                    outcome = if self.revision.current(&self.dir) {
                        remove(
                            &mut row,
                            &self.dir,
                            platform,
                            touched,
                            &mut result,
                            &mut links,
                            Some(worker),
                        )
                    } else {
                        Ok(Some(Skip::Settings))
                    };
                }
                self.permission_denied |= outcome.is_err();
            }
            match outcome {
                Ok(None) => {
                    changed.insert(row.path.parent().unwrap_or(Path::new("")).to_owned());
                    if row.permanent {
                        result.deleted += row.size;
                        result.delete_count += 1;
                    } else {
                        result.moved += row.size;
                        result.trash_count += 1;
                    }
                }
                Ok(Some(reason)) => result.skip(reason, &row.path),
                Err(err) => {
                    result.failed += 1;
                    result.error(format!("{} — {err}", row.path.display()));
                    links.on_failure(&mut row.stamp);
                    failures.push(row);
                }
            }
            result.processed += 1;
            control.advance();
        }
        for row in &mut failures {
            links.apply(&mut row.stamp);
        }
        failures.reverse();
        self.rows = failures;
        self.targets = result.targets.clone();
        result.duration_ms = started.elapsed().as_millis() as u64;
        (result, self)
    }
}

#[derive(Default)]
pub struct Control {
    stop: AtomicBool,
    completed: AtomicUsize,
    extra: AtomicUsize,
    task: std::sync::Mutex<String>,
    permission: std::sync::Mutex<Option<std::sync::mpsc::Sender<bool>>>,
}
impl Control {
    fn ask_permission(&self) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let Ok(mut pending) = self.permission.lock() else {
                return false;
            };
            if self.stopped() {
                return false;
            }
            *pending = Some(tx);
        }
        rx.recv().unwrap_or(false)
    }
    pub fn awaiting_permission(&self) -> bool {
        self.permission.lock().is_ok_and(|reply| reply.is_some())
    }
    pub fn answer_permission(&self, granted: bool) {
        if let Ok(mut pending) = self.permission.lock()
            && let Some(reply) = pending.take()
        {
            let _ = reply.send(granted);
        }
    }
    pub fn start(&self, name: &str) {
        if let Ok(mut task) = self.task.lock() {
            name.clone_into(&mut task)
        }
    }
    pub fn current(&self) -> String {
        self.task.lock().map(|s| s.clone()).unwrap_or_default()
    }
    pub fn advance(&self) {
        self.completed.fetch_add(1, Ordering::Relaxed);
    }
    pub fn total(&self, original: usize) -> usize {
        original + self.extra.load(Ordering::Relaxed)
    }
    pub fn completed(&self) -> usize {
        self.completed.load(Ordering::Relaxed)
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.answer_permission(false);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

const DIR: OFlags = OFlags::DIRECTORY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC)
    .union(OFlags::RDONLY);

fn access_denied(e: &anyhow::Error) -> bool {
    matches!(
        e.downcast_ref::<rustix::io::Errno>(),
        Some(&rustix::io::Errno::PERM | &rustix::io::Errno::ACCESS)
    ) || e
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

fn remove(
    row: &mut Row,
    dir: &Path,
    platform: &impl Platform,
    child_removed: bool,
    result: &mut Summary,
    links: &mut links::Links,
    mut admin: Option<&mut admin::Session>,
) -> Result<Option<Skip>> {
    validate_root(&row.root, dir)?;
    let Some(expected) = &row.volume else {
        return Ok(Some(Skip::Drive));
    };
    match inspect(&row.root) {
        Ok((_, identity)) if identity == row.identity => (),
        Ok(_) => return Ok(Some(Skip::Changed)),
        Err(e) if access_denied(&e) => return Err(e),
        _ => return Ok(Some(Skip::Missing)),
    }
    if !platform.volume(&row.root).is_ok_and(|v| v == **expected) {
        return Ok(Some(Skip::Drive));
    }
    let (parent, stat) = match resolve(&row.path) {
        Ok(data) => data,
        Err(e) if access_denied(&e) => return Err(e),
        Err(_) => return Ok(Some(Skip::Missing)),
    };
    if !row.stamp.matches(
        Stamp::new(&stat, &fs::fstat(&parent)?),
        child_removed,
        false,
    ) {
        return Ok(Some(Skip::Changed));
    }
    if row.directory {
        let folder = fs::openat(
            &parent,
            row.path.file_name().context("Missing name")?,
            DIR,
            Mode::empty(),
        )?;
        for entry in Dir::read_from(&folder)? {
            if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
                return Ok(Some(Skip::NotEmpty));
            }
        }
    }
    let name = row.path.file_name().context("Missing name")?;
    let base = row.path.parent().context("Missing parent")?;
    // Isolate a single entry before the final identity check. Never recursively clean
    // staging directories, even on error. RENAME_EXCL also protects a newly reused name.
    // arc4random takes no pointers and is always initialized by macOS.
    let token = format!(
        ".dustclean-stage-{:x}{:x}",
        unsafe { libc::arc4random() },
        unsafe { libc::arc4random() }
    );
    let before = row.stamp;
    let watch = links::Links::watch(&parent, name, before);
    let alternate = if admin.is_some() {
        Some(admin::create_stage(base, &token, stat.st_dev)?)
    } else {
        fs::mkdirat(&parent, &token, Mode::RWXU)?;
        None
    };
    let (stage_parent, location) = alternate
        .as_ref()
        .map_or((&parent, base), |(handle, location)| {
            (handle, location.as_path())
        });
    let staging = location.join(&token);
    let staged = staging.join(name);
    let operation = (|| -> Result<Option<Skip>> {
        let stage = fs::openat(stage_parent, &token, DIR, Mode::empty())?;
        if let Some(worker) = &mut admin {
            worker.stage(&row.path, row.stamp, &staging, &fs::fstat(&stage)?)?;
        } else {
            fs::renameat_with(&parent, name, &stage, name, RenameFlags::NOREPLACE)?;
        }
        let commit = (|| -> Result<Option<Skip>> {
            let actual = fs::statat(&stage, name, AtFlags::SYMLINK_NOFOLLOW)?;
            let container = fs::fstat(&stage)?;
            if !row
                .stamp
                .matches(Stamp::new(&actual, &container), child_removed, true)
            {
                return Ok(Some(Skip::Changed));
            }
            if row.directory {
                let folder = fs::openat(&stage, name, DIR, Mode::empty())?;
                for entry in Dir::read_from(&folder)? {
                    if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
                        return Ok(Some(Skip::NotEmpty));
                    }
                }
            }
            if row.permanent {
                fs::unlinkat(
                    &stage,
                    name,
                    if row.directory {
                        AtFlags::REMOVEDIR
                    } else {
                        AtFlags::empty()
                    },
                )?;
            } else {
                let (handle, current) = resolve(&staged)?;
                if fs::fstat(&handle)?.st_ino != container.st_ino
                    || current.st_dev != actual.st_dev
                    || current.st_ino != actual.st_ino
                {
                    return Ok(Some(Skip::Changed));
                }
                platform.trash(&staged)?;
            }
            Ok(None)
        })();
        let committed = matches!(commit, Ok(None));
        if committed && let Some(fd) = watch.as_ref() {
            links.record(fd, before, row.permanent);
        }
        if let Some(worker) = admin {
            if let Err(e) = worker.finish(committed) {
                if !committed {
                    anyhow::bail!("Recovery: {} — {e}", staged.display());
                }
                result.error(e.to_string());
            }
        } else if !committed {
            fs::renameat_with(&stage, name, &parent, name, RenameFlags::NOREPLACE)
                .with_context(|| format!("Recovery: {}", staged.display()))?;
        }
        if !committed {
            let restored = Stamp::new(
                &fs::statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW)?,
                &fs::fstat(&parent)?,
            );
            if row.stamp.matches(restored, child_removed, true) {
                row.stamp.changed = restored.changed;
                if let Some(fd) = watch.as_ref() {
                    links.record(fd, before, false);
                }
            }
        }
        commit
    })();
    let cleanup = fs::unlinkat(stage_parent, &token, AtFlags::REMOVEDIR);
    // A staging directory can acquire unrelated files. Never retry a committed
    // operation or remove those files to make directory cleanup succeed.
    if let Err(e) = cleanup {
        result.error(format!(
            "{} — Temporary directory remains: {e}",
            staging.display()
        ));
    }
    operation
}
