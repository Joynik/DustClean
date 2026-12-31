use super::*;
use dustclean::storage::PreparedSave;

#[derive(Default)]
pub(super) struct Scans {
    generation: u64,
    pending: HashMap<u64, u64>,
    add_epoch: u64,
    adding: usize,
}

impl Scans {
    pub(super) fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(super) fn adding(&self) -> bool {
        self.adding != 0
    }

    pub(super) fn cancel_additions(&mut self) {
        self.add_epoch += 1;
        self.adding = 0;
    }

    fn begin(&mut self, ids: impl Iterator<Item = u64>) -> u64 {
        self.generation += 1;
        self.pending.extend(ids.map(|id| (id, self.generation)));
        self.generation
    }

    // An entry ID can be reused after removing the last row.
    fn finish(&mut self, id: u64, generation: u64) -> bool {
        if self.pending.get(&id) != Some(&generation) {
            return false;
        }
        self.pending.remove(&id);
        true
    }
}

fn prepare_add(
    store: &Store,
    mut config: Config,
    paths: &[PathBuf],
) -> Result<(Config, PreparedSave)> {
    let mut id = config
        .entries
        .iter()
        .map(|e| e.id)
        .max()
        .unwrap_or_default();
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        id = id
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("No more entry IDs"))?;
        let mut e = Entry::new(id, path.clone(), &store.dir)?;
        e.volume = Mac.volume(path).ok().map(|v| v.uuid);
        entries.push(e);
    }
    config.insert_entries(entries)?;
    let save = store.prepare_save(&config)?;
    Ok((config, save))
}

impl Workspace {
    pub(super) fn add(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        if paths.is_empty() {
            return;
        }
        let config = self.config.clone();
        let start = config.entries.len();
        let epoch = self.scans.add_epoch;
        self.scans.adding += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (snapshot, paths, result) = cx
                .background_spawn(async move {
                    let result = prepare_add(&store, config, &paths);
                    (store, paths, result)
                })
                .await;
            this.update(cx, |s, cx| {
                if epoch != s.scans.add_epoch {
                    return;
                }
                s.scans.adding -= 1;
                cx.notify();
                if s.run.active.is_some() || s.run.pending.is_some() || s.pending.is_some() {
                    s.error = Some(s.text().add_cancelled().into());
                    return;
                }
                let Some(store) = &mut s.store else { return };
                // A concurrent add or preference change won. Validate against the new list.
                if *store != snapshot {
                    s.add(paths, cx);
                    return;
                }
                match result.and_then(|(config, save)| store.commit(save).map(|()| config)) {
                    Ok(config) => {
                        let added = config.entries[start..].to_vec();
                        s.apply_saved(config, cx);
                        s.scan_entries(added, cx);
                    }
                    Err(e) => s.error = Some(format!("{e:#}")),
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn forget_entry(&mut self, id: u64) {
        self.scans.pending.remove(&id);
        self.status.remove(&id);
        self.drives.remove(&id);
    }

    pub(super) fn rescan(&mut self, cx: &mut Context<Self>) {
        self.scans.pending.clear();
        self.drives.clear();
        self.status.clear();
        self.scan_entries(self.config.entries.clone(), cx);
    }

    pub(super) fn refresh_cleaned(&mut self, ids: &HashSet<u64>, cx: &mut Context<Self>) {
        let entries = self
            .config
            .entries
            .iter()
            .filter(|entry| ids.contains(&entry.id))
            .cloned()
            .collect();
        for &id in ids {
            self.forget_entry(id);
        }
        self.scan_entries(entries, cx);
    }

    fn scan_entries(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>) {
        cx.notify();
        let Some(store) = &self.store else { return };
        if entries.is_empty() {
            return;
        }
        let generation = self.scans.begin(entries.iter().map(|e| e.id));
        let dir = store.dir.clone();
        let exclusions = self.config.exclusions.clone();
        cx.spawn(async move |this, cx| {
            let scans = cx
                .background_spawn(async move {
                    let mut seen = HashMap::new();
                    let mut results = Vec::with_capacity(entries.len());
                    for e in &entries {
                        let mut volume = None;
                        let result = inspect(&e.path).and_then(|(_, key)| {
                            if let Some(other) = seen.insert(key, &e.name) {
                                anyhow::bail!("Duplicate of {other}")
                            }
                            volume = Mac.volume(&e.path).ok();
                            scan(e, &exclusions, &dir, false)
                        });
                        results.push((e.id, result, volume));
                    }
                    results
                })
                .await;
            this.update(cx, |s, cx| {
                let mut volumes = HashMap::new();
                for (id, result, volume) in scans {
                    if !s.scans.finish(id, generation) {
                        continue;
                    }
                    s.status.insert(id, result);
                    if let Some(v) = volume {
                        if v.external {
                            s.drives.insert(id, v.name);
                        }
                        volumes.insert(id, v.uuid);
                    }
                }
                if s.config
                    .entries
                    .iter()
                    .any(|e| e.volume.is_none() && volumes.contains_key(&e.id))
                {
                    let mut c = s.config.clone();
                    for e in &mut c.entries {
                        if let Some(uuid) = volumes.remove(&e.id) {
                            e.volume.get_or_insert(uuid);
                        }
                    }
                    s.save(c, cx);
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::Scans;

    #[test]
    fn overlapping_scans_ignore_replaced_rows_and_keep_other_results() {
        let mut scans = Scans::default();
        let startup = scans.begin(1..=2);
        let addition = scans.begin(3..=3);
        scans.pending.remove(&3);
        let replacement = scans.begin(3..=3);
        assert!(!scans.finish(3, addition));
        assert!(scans.finish(2, startup));
        assert!(scans.finish(3, replacement));
        assert!(scans.busy());
        assert!(scans.finish(1, startup));
        assert!(!scans.busy());
    }
}
