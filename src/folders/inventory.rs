use anyhow::{Context, Result, ensure};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags, Stat};
use std::{
    ffi::OsStr,
    os::fd::OwnedFd,
    os::unix::ffi::OsStrExt,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{Entry, Rules, validate_root};

const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);

fn kind(s: &Stat) -> FileType {
    FileType::from_raw_mode(s.st_mode)
}

pub(crate) fn resolve(path: &Path) -> Result<(OwnedFd, Stat)> {
    ensure!(path.is_absolute(), "Expected an absolute path");
    let mut parent = fs::open("/", DIRECTORY, Mode::empty())?;
    for part in path.parent().context("Root is protected")?.components() {
        match part {
            Component::RootDir => (),
            Component::Normal(name) => {
                parent = fs::openat(&parent, name, DIRECTORY, Mode::empty())?
            }
            _ => anyhow::bail!("Invalid path"),
        }
    }
    let root = fs::statat(
        &parent,
        path.file_name().context("Missing name")?,
        AtFlags::SYMLINK_NOFOLLOW,
    )?;

    ensure!(
        root.st_dev == fs::fstat(&parent)?.st_dev,
        "Volume roots are protected"
    );
    Ok((parent, root))
}

pub fn inspect(path: &Path) -> Result<(bool, (i32, u64))> {
    let (_, s) = resolve(path)?;
    ensure!(
        matches!(kind(&s), FileType::Directory | FileType::RegularFile),
        "Not a regular file or folder"
    );
    Ok((kind(&s) == FileType::Directory, (s.st_dev, s.st_ino)))
}

#[derive(Clone, Debug)]
pub struct Item {
    pub(crate) stamp: crate::cleanup::Stamp,
    pub relative: PathBuf,
    pub bytes: u64,
    pub directory: bool,
    pub eligible: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub total: u64,
    pub eligible: u64,
    pub count: usize,
    pub incomplete: usize,
    pub(crate) unreadable: Vec<PathBuf>,
    pub items: Vec<Item>,
}

struct Walk<'a> {
    entry: &'a Entry,
    keep: Rules,
    include: Rules,
    cutoff: Option<i64>,
    device: i32,
    details: bool,
    result: Inventory,
}

impl Walk<'_> {
    fn visit(
        &mut self,
        parent: &OwnedFd,
        path: &Path,
        s: Stat,
        protected: bool,
        included: bool,
    ) -> Result<bool> {
        let name = path.file_name().context("Missing item name")?;
        let directory = kind(&s) == FileType::Directory;
        ensure!(
            s.st_dev == self.device && path.components().count() <= 192 && path.to_str().is_some(),
            "Skipped mount, deep tree or invalid name"
        );
        let protected = name.as_bytes().starts_with(b".dustclean-stage-")
            || protected
            || self.keep.matches(path, directory)
            || (!self.entry.hidden
                && (name.as_bytes().starts_with(b".") || s.st_flags & 0x8000 != 0));
        let included = included || self.include.matches(path, directory);
        let mut eligible = !protected && included;
        let bytes = if directory {
            let fd = open_child(parent, name, &s)?;
            let complete = self.children(&fd, path, protected, included)?;
            eligible &= complete && self.cutoff.is_none();
            0
        } else {
            ensure!(
                matches!(kind(&s), FileType::RegularFile | FileType::Symlink),
                "Unsupported file type"
            );
            eligible &= self.cutoff.is_none_or(|cutoff| s.st_mtime < cutoff);
            u64::try_from(s.st_size)?
        };
        self.result.total += bytes;
        if eligible {
            self.result.eligible += bytes;
            self.result.count += 1;
        }
        if self.details {
            self.result.items.push(Item {
                stamp: crate::cleanup::Stamp::new(&s, &fs::fstat(parent)?),
                relative: path.to_owned(),
                bytes,
                directory,
                eligible,
            });
        }
        Ok(eligible)
    }

    fn children(
        &mut self,
        fd: &OwnedFd,
        base: &Path,
        protected: bool,
        included: bool,
    ) -> Result<bool> {
        let mut all = true;
        for entry in Dir::read_from(fd)? {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            let child = fs::statat(fd, name, AtFlags::SYMLINK_NOFOLLOW)
                .map_err(anyhow::Error::from)
                .and_then(|s| self.visit(fd, &base.join(name), s, protected, included));
            match child {
                Ok(can_delete) => all &= can_delete,
                Err(_) => {
                    self.result.incomplete += 1;
                    if self.details {
                        self.result
                            .unreadable
                            .push(self.entry.path.join(base).join(name));
                    }
                    all = false;
                }
            }
        }
        Ok(all)
    }
}

fn open_child(parent: &OwnedFd, name: &OsStr, s: &Stat) -> Result<OwnedFd> {
    let fd = fs::openat(parent, name, DIRECTORY, Mode::empty())?;
    let actual = fs::fstat(&fd)?;
    ensure!(
        actual.st_dev == s.st_dev && actual.st_ino == s.st_ino,
        "Folder changed"
    );
    Ok(fd)
}

/// Summary scans retain no filenames. Detailed scans are requested explicitly.
pub fn scan(entry: &Entry, global: &[String], config: &Path, details: bool) -> Result<Inventory> {
    validate_root(&entry.path, config)?;
    let (parent, s) = resolve(&entry.path)?;
    ensure!(
        kind(&s)
            == if entry.directory {
                FileType::Directory
            } else {
                FileType::RegularFile
            },
        "Entry type changed"
    );
    let name = entry.path.file_name().context("Missing entry name")?;
    let mut rules = global.to_vec();
    rules.extend(entry.keep.iter().cloned());
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    let mut walk = Walk {
        entry,
        keep: Rules::parse(&rules)?,
        include: Rules::parse(&entry.include)?,
        cutoff: entry.days.map(|d| now - i64::from(d) * 86400),
        device: s.st_dev,
        details,
        result: Inventory::default(),
    };
    if entry.directory {
        let fd = open_child(&parent, name, &s)?;
        walk.children(&fd, Path::new(""), false, !entry.only)?;
    } else {
        walk.visit(&parent, Path::new(name), s, false, !entry.only)?;
    }
    Ok(walk.result)
}
