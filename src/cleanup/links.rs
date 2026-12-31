//! Observe a shared inode through the rename and unlink. Never accept a new
//! ctime merely because another path used to point at the same inode.
use super::*;
use std::{collections::HashMap, ffi::OsStr, os::fd::OwnedFd};

#[derive(Default)]
pub(super) struct Links(HashMap<(i32, u64), (Stamp, Stamp)>);

impl Links {
    pub(super) fn apply(&self, stamp: &mut Stamp) {
        if let Some((before, after)) = self.0.get(&(stamp.device, stamp.inode))
            && stamp.same_file(*before)
        {
            stamp.changed = after.changed;
            stamp.links = after.links;
        }
    }

    // A failed Trash operation restores its path and changes ctime again.
    // Normalize only a verified rollback so later mutations can be applied
    // to every retry row from the same original snapshot.
    pub(super) fn on_failure(&self, stamp: &mut Stamp) {
        if let Some((before, after)) = self.0.get(&(stamp.device, stamp.inode))
            && stamp.same_file(*after)
        {
            stamp.changed = before.changed;
            stamp.links = before.links;
        }
    }

    pub(super) fn watch(parent: &OwnedFd, name: &OsStr, stamp: Stamp) -> Option<OwnedFd> {
        if stamp.links <= 1 || FileType::from_raw_mode(stamp.mode) != FileType::RegularFile {
            return None;
        }
        // O_EVTONLY obtains metadata without reading file contents. If a file
        // cannot be observed, leave all subsequent identity checks strict.
        let flags =
            OFlags::from_bits_retain(libc::O_EVTONLY as _) | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let fd = fs::openat(parent, name, flags, Mode::empty()).ok()?;
        let state = fs::fstat(&fd).ok()?;
        stamp.same_file(Stamp::new(&state, &state)).then_some(fd)
    }

    pub(super) fn record(&mut self, fd: &OwnedFd, before: Stamp, unlinked: bool) {
        let Ok(state) = fs::fstat(fd) else { return };
        let after = Stamp::new(&state, &state);
        let mut expected = before;
        expected.changed = after.changed;
        expected.links -= u16::from(unlinked);
        if expected.same_file(after) {
            self.0
                .entry((before.device, before.inode))
                .and_modify(|pair| pair.1 = after)
                .or_insert((before, after));
        }
    }
}

impl Stamp {
    fn same_file(self, other: Self) -> bool {
        Self {
            parent: other.parent,
            ..self
        } == other
    }
}
