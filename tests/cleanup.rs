use anyhow::Result;
use dustclean::{
    cleanup::{Control, Plan},
    folders::Entry,
    history::{self, Summary},
    platform::{Mac, Platform, Volume},
    storage::{Config, Store},
};
use std::{
    cell::Cell,
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Fake {
    external: bool,
    changed: Cell<bool>,
    trash: Option<PathBuf>,
    calls: Cell<usize>,
}
impl Platform for Fake {
    fn volume(&self, _: &Path) -> Result<Volume> {
        Ok(Volume {
            uuid: self.changed.get().to_string(),
            name: "Test".into(),
            external: self.external,
        })
    }
    fn trash(&self, path: &Path) -> Result<()> {
        self.calls.set(self.calls.get() + 1);
        let target = self
            .trash
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("permission denied"))?;
        fs::rename(path, target.join(path.file_name().unwrap()))?;
        Ok(())
    }
}
fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let root = base.join("selected");
    fs::create_dir(&root).unwrap();
    (tmp, root, base.join("profile"))
}
fn plan(root: &Path, dir: &Path, fake: &Fake, permanent: bool) -> Plan {
    let mut c = Config {
        permanent,
        ..Default::default()
    };
    c.entries.push(Entry::new(1, root.to_owned(), dir).unwrap());
    Plan::prepare(&c, dir, &[1].into(), fake).unwrap()
}
#[test]
fn frozen_plan_skips_changes_and_keeps_new_children_and_targets_of_links() {
    let (_tmp, root, dir) = setup();
    let fake = Fake::default();
    fs::create_dir(root.join("sub")).unwrap();
    for name in ["changed", "replaced", "sub/a", "leaf"] {
        fs::write(root.join(name), "old").unwrap();
    }
    fs::create_dir(&dir).unwrap();
    let secret = dir.join("secret");
    fs::write(&secret, "private").unwrap();
    symlink(&secret, root.join("link")).unwrap();
    let p = plan(&root, &dir, &fake, true);
    fs::write(root.join("sub/new"), "new").unwrap();
    fs::write(root.join("changed"), "new value").unwrap();
    fs::rename(root.join("replaced"), root.join("moved")).unwrap();
    fs::write(root.join("replaced"), "old").unwrap();
    let (s, _) = p.run(&fake, &Control::default(), true);
    assert_eq!((s.delete_count, s.failed, s.skipped), (3, 0, 3));
    for name in ["changed", "replaced", "sub/new", "moved"] {
        assert!(root.join(name).exists())
    }
    assert!(!root.join("sub/a").exists());
    assert!(fs::symlink_metadata(root.join("link")).is_err());
    assert_eq!(fs::read_to_string(secret).unwrap(), "private");
}
#[test]
fn external_needs_notice_and_same_volume() {
    let (_tmp, root, dir) = setup();
    let fake = Fake {
        external: true,
        ..Default::default()
    };
    let file = root.join("single");
    fs::write(&file, "abc").unwrap();
    let make = || plan(&file, &dir, &fake, false);
    let p = make();
    assert_eq!(p.totals(), (0, 3));
    assert_eq!(p.run(&fake, &Control::default(), false).0.skipped, 1);
    let p = make();
    fake.changed.set(true);
    assert_eq!(p.run(&fake, &Control::default(), true).0.skipped, 1);
    fake.changed.set(false);
    assert_eq!(make().run(&fake, &Control::default(), true).0.deleted, 3);
    assert!(!file.exists());
    assert!(root.exists());
    assert_eq!(fake.calls.get(), 0);
}
#[test]
fn stop_and_subtree_exclusion_preserve_data() {
    let (_tmp, root, dir) = setup();
    let fake = Fake::default();
    fs::create_dir(root.join("d")).unwrap();
    fs::write(root.join("d/item"), "keep").unwrap();
    let mut p = plan(&root, &dir, &fake, true);
    p.check(0, false, true);
    p.check(1, true, false);
    assert_eq!(p.count(), 0);
    assert_eq!(p.run(&fake, &Control::default(), true).0.processed, 0);
    let stop = Control::default();
    stop.stop();
    assert!(
        plan(&root, &dir, &fake, true)
            .run(&fake, &stop, true)
            .0
            .stopped
    );
    assert!(root.join("d/item").exists());
}
#[test]
fn trash_failure_restores_item_and_retries_only_failures() {
    let (_tmp, root, dir) = setup();
    let mut fake = Fake::default();
    fs::create_dir(&dir).unwrap();
    fs::write(root.join("one"), "abc").unwrap();
    let (s, retry) = plan(&root, &dir, &fake, false).run(&fake, &Control::default(), true);
    assert_eq!((s.failed, s.deleted), (1, 0));
    assert!(root.join("one").exists());
    fs::write(root.join("two"), "new").unwrap();
    fake.trash = Some(dir.clone());
    let (s, _) = retry.run(&fake, &Control::default(), true);
    assert_eq!(s.moved, 3);
    assert!(root.join("two").exists());
    assert!(dir.join("one").exists());
}
#[test]
fn history_retains_last_ten_and_import_drops_consent() {
    let (_tmp, root, dir) = setup();
    for n in 0..12 {
        history::record(
            &dir,
            Some(&Summary {
                processed: n,
                ..Default::default()
            }),
        )
        .unwrap();
    }
    let rows = history::load(&dir).unwrap();
    assert_eq!(
        (rows.len(), rows[0].processed, rows[9].processed),
        (10, 11, 2)
    );
    let (mut store, mut c) = Store::open(dir.clone()).unwrap();
    c.consent = true;
    store.save(&c).unwrap();
    let file = root.join("export");
    store.export(&c, &file).unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("consent"));
    assert!(
        !Store::import(&dir, &dir.join("config.toml"))
            .unwrap()
            .consent
    );
    fs::write(&file, "bad [").unwrap();
    assert!(Store::import(&dir, &file).is_err());
    store.unchanged().unwrap();
    history::record(&dir, None).unwrap();
    assert!(history::load(&dir).unwrap().is_empty());
}
#[test]
fn mac_volume_has_stable_local_identity_on_tempdir() {
    let (_tmp, root, _) = setup();
    let v = Mac.volume(&root).unwrap();
    assert_eq!(v, Mac.volume(&root).unwrap());
    assert!(!v.uuid.is_empty());
}

#[test]
fn a_directory_changed_since_review_is_kept_even_when_reviewed_children_were_removed() {
    let (_tmp, root, dir) = setup();
    let fake = Fake::default();
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("old"), "x").unwrap();
    let plan = plan(&root, &dir, &fake, true);
    fs::File::open(&sub)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1))
        .unwrap();
    let (s, _) = plan.run(&fake, &Control::default(), true);
    assert!(sub.is_dir());
    assert_eq!(s.skipped, 1);
}
#[test]
fn cleanup_rejects_parents_of_protected_system_data() {
    let (_tmp, _, dir) = setup();
    assert!(dustclean::folders::validate_root(Path::new("/private/var"), &dir).is_err());
}
#[test]
fn settings_replaced_after_review_cancel_the_plan() {
    let (_tmp, root, dir) = setup();
    let fake = Fake::default();
    fs::write(root.join("one"), "x").unwrap();
    let (mut store, mut data) = Store::open(dir.clone()).unwrap();
    data.entries
        .push(Entry::new(1, root.clone(), &dir).unwrap());
    data.permanent = true;
    store.save(&data).unwrap();
    let p = Plan::prepare(&data, &dir, &[1].into(), &fake).unwrap();
    data.exclusions.push("*".into());
    store.save(&data).unwrap();
    let (summary, _) = p.run(&fake, &Control::default(), true);
    assert!(root.join("one").exists());
    assert_eq!(summary.skipped, 1);
}
#[test]
fn removes_an_unchanged_empty_directory_after_its_children() {
    let (_tmp, root, dir) = setup();
    let fake = Fake::default();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/file"), "sample").unwrap();
    let (s, _) = plan(&root, &dir, &fake, true).run(&fake, &Control::default(), true);
    assert_eq!(s.delete_count, 2, "{s:?}");
    assert!(!root.join("sub").exists())
}

#[test]
fn mixed_drives_use_separate_destinations_and_skip_unverified_entries() {
    struct Mixed(PathBuf);
    impl Platform for Mixed {
        fn volume(&self, path: &Path) -> Result<Volume> {
            if path.ends_with("unknown") {
                anyhow::bail!("No identity")
            }
            Ok(Volume {
                uuid: "local".into(),
                name: "Studio".into(),
                external: path.ends_with("external"),
            })
        }
        fn trash(&self, path: &Path) -> Result<()> {
            fs::rename(path, &self.0)?;
            Ok(())
        }
    }
    let (_tmp, root, dir) = setup();
    let mut config = Config::default();
    for (id, name) in [(1, "internal"), (2, "external"), (3, "unknown")] {
        let path = root.join(name);
        fs::write(&path, vec![0; id]).unwrap();
        config
            .entries
            .push(Entry::new(id as u64, path, &dir).unwrap())
    }
    let platform = Mixed(root.join("trash"));
    let plan = Plan::prepare(&config, &dir, &[1, 2, 3].into(), &platform).unwrap();
    assert_eq!(plan.totals(), (1, 2));
    assert_eq!(plan.drives(), ["Studio"].into());
    let (r, _) = plan.run(&platform, &Control::default(), true);
    assert_eq!((r.moved, r.deleted, r.skipped), (1, 2, 1));
    assert!(root.join("unknown").exists());
    assert!(root.join("trash").exists());
    assert!(!root.join("external").exists());
}
#[test]
fn swapped_parent_symlink_cannot_redirect_deletion() {
    let (_tmp, root, dir) = setup();
    let fake = Fake::default();
    let child = root.join("sub");
    fs::create_dir(&child).unwrap();
    fs::write(child.join("file"), "old").unwrap();
    let p = plan(&root, &dir, &fake, true);
    fs::rename(&child, &dir).unwrap();
    symlink(&dir, &child).unwrap();
    let (s, _) = p.run(&fake, &Control::default(), true);
    assert_eq!(s.delete_count, 0);
    assert_eq!(fs::read_to_string(dir.join("file")).unwrap(), "old");
}

#[test]
fn preview_distinguishes_empty_files_from_an_empty_selection() {
    let (_tmp, root, dir) = setup();
    fs::write(root.join("empty"), "").unwrap();
    fs::write(root.join("keep"), "kept").unwrap();
    let fake = Fake {
        external: true,
        ..Default::default()
    };
    let mut p = plan(&root, &dir, &fake, false);
    let keep = p
        .rows
        .iter()
        .position(|r| r.path.ends_with("keep"))
        .unwrap();
    p.check(keep, false, false);
    let selection = p.selection();
    assert_eq!((selection.trash_count, selection.delete_count), (0, 1));
    assert_eq!(
        (
            selection.trash_bytes,
            selection.delete_bytes,
            selection.kept_bytes
        ),
        (0, 0, 4)
    );
    assert!(selection.drives.contains("Test"));
    p.check(1 - keep, false, false);
    let empty = p.selection();
    assert_eq!(empty.delete_count, 0);
    assert!(empty.drives.is_empty());
}

#[test]
fn stage_cleanup_warning_does_not_retry_a_trashed_file() {
    struct BusyStage(Fake);
    impl Platform for BusyStage {
        fn volume(&self, path: &Path) -> Result<Volume> {
            self.0.volume(path)
        }
        fn trash(&self, path: &Path) -> Result<()> {
            self.0.trash(path)?;
            fs::write(path.with_file_name("late"), "preserve")?;
            Ok(())
        }
    }
    let (_tmp, root, dir) = setup();
    fs::create_dir(&dir).unwrap();
    let platform = BusyStage(Fake {
        trash: Some(dir.clone()),
        ..Default::default()
    });
    fs::write(root.join("sample"), "abc").unwrap();
    let (s, retry) =
        plan(&root, &dir, &platform.0, false).run(&platform, &Control::default(), true);
    assert_eq!(
        (s.trash_count, s.moved, s.failed, retry.count()),
        (1, 3, 0, 0)
    );
    assert!(s.errors.iter().any(|e| e.contains(".dustclean-stage-")));
    assert_eq!(fs::read_to_string(dir.join("sample")).unwrap(), "abc");
    let stage = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
    assert_eq!(fs::read_to_string(stage.join("late")).unwrap(), "preserve");
}
