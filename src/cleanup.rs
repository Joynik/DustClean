use crate::{
    folders::{inspect, inventory::resolve, scan, validate_root},
    history::Summary,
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
    dir: PathBuf,
    targets: Vec<String>,
    revision: Revision,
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
                continue;
            };
            let volume = platform
                .volume(&root)
                .ok()
                .filter(|v| e.volume.as_ref().is_none_or(|uuid| *uuid == v.uuid))
                .map(Arc::new);
            if volume.is_none() {
                plan.warnings.push(e.name.clone());
            }
            let Ok(i) = scan(e, &config.exclusions, dir, true) else {
                plan.incomplete += 1;
                continue;
            };
            if !inspect(&root).is_ok_and(|(_, current)| current == identity) {
                plan.incomplete += 1;
                continue;
            }
            plan.incomplete += i.incomplete;
            for item in i.items {
                let path = if e.directory {
                    root.join(&item.relative)
                } else {
                    e.path.clone()
                };
                plan.rows.push(Row {
                    id: e.id,
                    path,
                    relative: item.relative,
                    directory: item.directory,
                    eligible: item.eligible,
                    checked: item.eligible && volume.is_some(),
                    size: item.bytes,
                    stamp: item.stamp,
                    root: root.clone(),
                    identity,
                    volume: volume.clone(),
                    permanent: config.permanent || volume.as_ref().is_some_and(|v| v.external),
                });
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
    pub fn run(
        mut self,
        platform: &impl Platform,
        control: &Control,
        notice: bool,
    ) -> (Summary, Self) {
        let started = Instant::now();
        let mut result = Summary::start(std::mem::take(&mut self.targets), false);
        result.skipped = self.incomplete + self.warnings.len();
        result.errors = std::mem::take(&mut self.warnings);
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
            let outcome =
                if !self.revision.current(&self.dir) || row.external().is_some() && !notice {
                    Ok(false)
                } else {
                    let touched = changed.contains(&row.path);
                    remove(&mut row, &self.dir, platform, touched, &mut result)
                };
            match outcome {
                Ok(true) => {
                    changed.insert(row.path.parent().unwrap_or(Path::new("")).to_owned());
                    if row.permanent {
                        result.deleted += row.size;
                        result.delete_count += 1;
                    } else {
                        result.moved += row.size;
                        result.trash_count += 1;
                    }
                }
                Ok(false) => {
                    result.skipped += 1;
                    result.error(row.path.display().to_string());
                }
                Err(err) => {
                    result.failed += 1;
                    result.error(format!("{} — {err}", row.path.display()));
                    failures.push(row);
                }
            }
            result.processed += 1;
            control.advance();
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
    task: std::sync::Mutex<String>,
}
impl Control {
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
    pub fn completed(&self) -> usize {
        self.completed.load(Ordering::Relaxed)
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release)
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

const DIR: OFlags = OFlags::DIRECTORY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC)
    .union(OFlags::RDONLY);

fn remove(
    row: &mut Row,
    dir: &Path,
    platform: &impl Platform,
    child_removed: bool,
    result: &mut Summary,
) -> Result<bool> {
    validate_root(&row.root, dir)?;
    let Some(expected) = &row.volume else {
        return Ok(false);
    };
    if !inspect(&row.root).is_ok_and(|(_, i)| i == row.identity)
        || !platform.volume(&row.root).is_ok_and(|v| v == **expected)
    {
        return Ok(false);
    }
    let (parent, stat) = match resolve(&row.path) {
        Ok(data) => data,
        Err(e)
            if matches!(
                e.downcast_ref::<rustix::io::Errno>(),
                Some(&rustix::io::Errno::PERM | &rustix::io::Errno::ACCESS)
            ) =>
        {
            return Err(e);
        }
        Err(_) => return Ok(false),
    };
    if !row.stamp.matches(
        Stamp::new(&stat, &fs::fstat(&parent)?),
        child_removed,
        false,
    ) {
        return Ok(false);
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
                return Ok(false);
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
    fs::mkdirat(&parent, &token, Mode::RWXU)?;
    let staged = base.join(&token).join(name);
    let operation = (|| -> Result<bool> {
        let stage = fs::openat(&parent, &token, DIR, Mode::empty())?;
        fs::renameat_with(&parent, name, &stage, name, RenameFlags::NOREPLACE)?;
        let commit = (|| -> Result<bool> {
            let actual = fs::statat(&stage, name, AtFlags::SYMLINK_NOFOLLOW)?;
            let container = fs::fstat(&stage)?;
            if !row
                .stamp
                .matches(Stamp::new(&actual, &container), child_removed, true)
            {
                return Ok(false);
            }
            if row.directory {
                let folder = fs::openat(&stage, name, DIR, Mode::empty())?;
                for entry in Dir::read_from(&folder)? {
                    if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
                        return Ok(false);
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
                    return Ok(false);
                }
                platform.trash(&staged)?;
            }
            Ok(true)
        })();
        if !matches!(commit, Ok(true)) {
            fs::renameat_with(&stage, name, &parent, name, RenameFlags::NOREPLACE)
                .with_context(|| format!("Recovery: {}", staged.display()))?;
            let restored = Stamp::new(
                &fs::statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW)?,
                &fs::fstat(&parent)?,
            );
            if row.stamp.matches(restored, child_removed, true) {
                row.stamp.changed = restored.changed;
            }
        }
        commit
    })();
    let cleanup = fs::unlinkat(&parent, &token, AtFlags::REMOVEDIR);
    // A staging directory can acquire unrelated files. Never retry a committed
    // operation or remove those files to make directory cleanup succeed.
    if let Err(e) = cleanup {
        result.error(format!(
            "{} — Temporary directory remains: {e}",
            base.join(&token).display()
        ));
    }
    operation
}
