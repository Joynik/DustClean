//! The review fixes the identity of existing items, not the contents of an
//! approved folder. Scan once more at confirmation, never on a failed-item retry.
use super::*;
use crate::folders::{Entry, Item};

#[derive(Debug)]
pub(super) struct Scope {
    pub id: u64,
    pub root: Arc<PathBuf>,
    pub identity: (i32, u64),
    pub volume: Option<Arc<Volume>>,
    pub permanent: bool,
}

impl Scope {
    pub(super) fn row(&self, item: Item, directory: bool) -> Row {
        Row {
            id: self.id,
            path: if directory {
                self.root.join(&item.relative)
            } else {
                (*self.root).clone()
            },
            relative: item.relative,
            directory: item.directory,
            eligible: item.eligible,
            checked: item.eligible && self.volume.is_some(),
            size: item.bytes,
            stamp: item.stamp,
            root: self.root.clone(),
            identity: self.identity,
            volume: self.volume.clone(),
            permanent: self.permanent,
        }
    }

    fn current(&self, entry: &Entry, platform: &impl Platform) -> bool {
        entry.directory
            && entry.path == *self.root
            && inspect(&entry.path).is_ok_and(|(_, key)| key == self.identity)
            && self
                .volume
                .as_ref()
                .is_some_and(|expected| platform.volume(&entry.path).is_ok_and(|v| v == **expected))
    }
}

impl Plan {
    pub fn folder_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.folders.iter().map(|scope| scope.id)
    }

    pub fn can_add(&self) -> bool {
        !self.folders.is_empty()
    }

    pub fn folder_drives(&self) -> impl Iterator<Item = &str> {
        self.folders.iter().filter_map(|scope| {
            scope
                .volume
                .as_ref()
                .filter(|v| v.external)
                .map(|v| v.name.as_str())
        })
    }

    pub fn may_delete_permanently(&self) -> bool {
        self.folders.iter().any(|scope| scope.permanent)
    }

    pub fn include_new(&mut self, config: &Config, platform: &impl Platform, control: &Control) {
        if !self.revision.current(&self.dir) {
            return;
        }
        let mut additions = Vec::new();
        self.kept.extend(self.unreadable.iter().cloned());
        for scope in &self.folders {
            if control.stopped() {
                return;
            }
            let Some(entry) = config.entries.iter().find(|e| e.id == scope.id) else {
                continue;
            };
            if !scope.current(entry, platform) {
                continue;
            }
            let Ok(fresh) = scan(entry, &config.exclusions, &self.dir, true) else {
                self.unreadable.push((*scope.root).clone());
                continue;
            };
            if !scope.current(entry, platform) {
                continue;
            }
            self.unreadable.extend(fresh.unreadable);
            // A path below a replaced directory was never authorized. Fresh
            // inventory lists descendants first, so visit it in reverse here.
            let mut replaced = HashSet::new();
            for item in fresh.items.into_iter().rev() {
                let path = scope.root.join(&item.relative);
                if let Ok(i) = self.rows.binary_search_by(|old| old.path.cmp(&path)) {
                    let old = &self.rows[i];
                    if item.directory
                        && (!old.directory
                            || old.stamp.inode != item.stamp.inode
                            || old.stamp.birth != item.stamp.birth
                            || old.stamp.parent != item.stamp.parent)
                    {
                        replaced.insert(path);
                    }
                    continue;
                }
                if item.eligible
                    && !path
                        .ancestors()
                        .any(|p| self.kept.contains(p) || replaced.contains(p))
                {
                    additions.push(scope.row(item, true));
                }
            }
        }
        if !additions.is_empty() {
            control.extra.store(additions.len(), Ordering::Relaxed);
            self.rows.extend(additions);
            self.rows.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        }
        self.unreadable.sort_unstable();
        self.unreadable.dedup();
        self.incomplete = self.unreadable.len();
    }
}
