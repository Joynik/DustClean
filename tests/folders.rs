use dustclean::{
    folders::{Entry, Rules, scan, validate_root},
    storage::{Config, Language, Store},
};
use std::{fs, os::unix::fs::symlink, path::PathBuf, time::Duration};
use tempfile::TempDir;

fn setup() -> (TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let root = base.join("example");
    fs::create_dir(&root).unwrap();
    (tmp, root, base.join("profile"))
}

#[test]
fn recursive_rules_protect_ancestors_and_count_each_item_once() {
    let (_tmp, root, dir) = setup();
    fs::create_dir_all(root.join("Backup/sub")).unwrap();
    fs::create_dir(root.join("Important")).unwrap();
    for (path, bytes) in [
        ("Backup/top.zip", 1),
        ("Backup/sub/test.zip", 2),
        ("Important/file", 4),
        (".hidden", 8),
        ("a.log", 16),
        ("Backup/sub/a.log", 32),
        ("b", 64),
    ] {
        fs::write(root.join(path), vec![0; bytes]).unwrap();
    }
    let mut e = Entry::new(1, root, &dir).unwrap();
    e.keep = vec![
        "Important/".into(),
        "Backup/**/*.zip".into(),
        "a.log".into(),
    ];
    let i = scan(&e, &["*.log".into()], &dir, true).unwrap();
    assert_eq!(
        (i.total, i.eligible, i.count, i.incomplete),
        (127, 72, 2, 0)
    );
    assert!(i.items.iter().filter(|v| v.directory).all(|v| !v.eligible));
    e.hidden = false;
    e.only = true;
    assert_eq!(scan(&e, &[], &dir, false).unwrap().eligible, 0);
    e.include = vec!["*".into()];
    assert_eq!(
        scan(&e, &["*.log".into()], &dir, false).unwrap().eligible,
        64
    );
}

#[test]
fn paths_and_names_are_distinct() {
    let r = Rules::parse(&["./a.txt".into(), "Data/conf".into(), "Important/".into()]).unwrap();
    assert!(r.matches("a.txt".as_ref(), false));
    assert!(!r.matches("sub/a.txt".as_ref(), false));
    assert!(r.matches("Data/conf".as_ref(), false));
    assert!(!r.matches("sub/Data/conf".as_ref(), false));
    assert!(!r.matches("Important".as_ref(), false));
    assert!(Rules::parse(&["[".into()]).is_err());
}

#[test]
fn refuses_links_as_roots_and_never_descends_into_links() {
    let (_tmp, root, dir) = setup();
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("secret"), [0; 1000]).unwrap();
    symlink(&dir, root.join("link")).unwrap();
    assert!(Entry::new(1, root.join("link"), &dir).is_err());
    assert!(Entry::new(1, root.join("link/secret"), &dir).is_err());
    let e = Entry::new(1, root.clone(), &dir).unwrap();
    let i = scan(&e, &[], &dir, true).unwrap();
    assert_eq!(i.items.len(), 1);
    assert!(i.total < 1000);
    fs::rename(&root, root.with_extension("moved")).unwrap();
    symlink(&dir, &root).unwrap();
    assert!(scan(&e, &[], &dir, true).is_err());
}

#[test]
fn age_checks_files_and_missing_targets_can_return() {
    let (_tmp, root, dir) = setup();
    let file = root.join("log");
    fs::write(&file, [0; 9]).unwrap();
    let mut e = Entry::new(1, file.clone(), &dir).unwrap();
    e.days = Some(30);
    assert_eq!(scan(&e, &[], &dir, false).unwrap().eligible, 0);
    fs::File::open(&file)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100))
        .unwrap();
    assert_eq!(scan(&e, &[], &dir, false).unwrap().eligible, 9);
    fs::remove_file(&file).unwrap();
    assert!(scan(&e, &[], &dir, false).is_err());
    fs::write(&file, [0; 2]).unwrap();
    assert_eq!(scan(&e, &[], &dir, false).unwrap().total, 2);
}

#[test]
fn settings_reject_overlaps_protected_paths_and_unknown_fields() {
    let (_tmp, root, dir) = setup();
    for path in [
        "/",
        "/Volumes",
        "/Volumes/Test",
        "/System/test/foo",
        "/Applications/Test.app",
        "/Users/test",
        "/a/b/../c",
    ] {
        assert!(validate_root(path.as_ref(), &dir).is_err(), "{path}");
    }
    assert!(validate_root(&dir, &dir).is_err());
    let mut c = Config::default();
    fs::create_dir(root.join("child")).unwrap();
    c.entries = vec![
        Entry::new(1, root.clone(), &dir).unwrap(),
        Entry::new(2, root.join("child"), &dir).unwrap(),
    ];
    assert!(c.validate(&dir).is_err());
    c.entries.reverse();
    assert!(c.validate(&dir).is_err());
    assert!(toml::from_str::<Config>("unknown = 1").is_err());
}

#[test]
fn atomic_changes_detect_conflicts_and_recover_last_good_settings() {
    let (_tmp, root, dir) = setup();
    let (mut store, mut c) = Store::open(dir.clone()).unwrap();
    let mut entry = Entry::new(1, root, &dir).unwrap();
    entry.selected = false;
    c.entries.push(entry);
    store.save(&c).unwrap();
    c.language = Language::Uk;
    store.save(&c).unwrap();
    let (_, saved) = Store::open(dir.clone()).unwrap();
    assert!(!saved.entries[0].selected);
    assert_eq!(saved.language, Language::Uk);
    let file = dir.join("config.toml");
    fs::write(&file, "bad [").unwrap();
    assert!(Store::open(dir.clone()).is_err());
    assert!(store.save(&c).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "bad [");
    let (_, recovered) = Store::recover(dir.clone()).unwrap();
    assert_eq!(recovered.language, Language::En);
    assert!(!recovered.entries[0].selected);
    assert!(
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .any(|f| fs::read_to_string(f.path()).unwrap() == "bad [")
    );
}

#[test]
fn configuration_rejects_aliases_and_symlink_ancestors_but_allows_missing_entries() {
    let (_tmp, root, dir) = setup();
    fs::create_dir(&dir).unwrap();
    let first = root.join("first");
    let second = root.join("second");
    fs::write(&first, b"content").unwrap();
    fs::hard_link(&first, &second).unwrap();
    let mut c = Config::default();
    c.entries.push(Entry::new(1, first, &dir).unwrap());
    c.entries.push(Entry::new(2, second.clone(), &dir).unwrap());
    let write =
        |c: &Config| fs::write(dir.join("config.toml"), toml::to_string(c).unwrap()).unwrap();
    write(&c);
    assert!(
        Store::open(dir.clone()).is_err(),
        "accepted a duplicate file identity"
    );
    fs::remove_file(second).unwrap();
    assert!(Store::open(dir.clone()).is_ok());
    symlink(&root, root.join("alias")).unwrap();
    c.entries[1].path = root.join("alias/first");
    write(&c);
    assert!(Store::open(dir).is_err(), "followed a parent link");
}

#[test]
fn corrupted_backup_cannot_replace_damaged_settings() {
    let (_tmp, _, dir) = setup();
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("config.toml"), "damaged").unwrap();
    fs::write(dir.join("config.toml.bak"), "version = 9000").unwrap();
    assert!(Store::recover(dir.clone()).is_err());
    assert_eq!(
        fs::read_to_string(dir.join("config.toml")).unwrap(),
        "damaged"
    );
}

#[test]
fn picked_exception_preserves_the_literal_path_only() {
    let (_tmp, root, dir) = setup();
    fs::create_dir(root.join("sub")).unwrap();
    for path in ["[1]*.txt", "1a.txt", "sub/[1]*.txt"] {
        fs::write(root.join(path), [0; 12]).unwrap();
    }
    let mut entry = Entry::new(1, root, &dir).unwrap();
    entry
        .keep
        .push(format!("./{}", globset::escape("[1]*.txt")));
    let s = scan(&entry, &[], &dir, true).unwrap();
    assert_eq!((s.total, s.eligible), (36, 24));
    assert!(
        s.items
            .iter()
            .any(|r| r.relative == std::path::Path::new("[1]*.txt") && !r.eligible)
    );
}

#[test]
fn adding_two_distinct_entries_accepts_both_and_rejects_a_hardlink() {
    let (_tmp, root, dir) = setup();
    let mut c = Config::default();
    for (id, name) in [(1, "a"), (2, "b")] {
        fs::write(root.join(name), name).unwrap();
        c.insert_entry(Entry::new(id, root.join(name), &dir).unwrap())
            .unwrap();
    }
    fs::hard_link(root.join("a"), root.join("alias")).unwrap();
    assert!(
        c.insert_entry(Entry::new(3, root.join("alias"), &dir).unwrap())
            .is_err()
    );
    assert_eq!(c.entries.len(), 2);
}

#[test]
fn picked_exceptions_handle_a_literal_backslash() {
    let (_tmp, root, dir) = setup();
    fs::write(root.join(r"a\b"), "1").unwrap();
    fs::write(root.join("ab"), "22").unwrap();
    let mut entry = Entry::new(1, root, &dir).unwrap();
    entry.keep.push(format!("./{}", globset::escape(r"a\b")));
    let items = scan(&entry, &[], &dir, true).unwrap();
    assert_eq!(items.eligible, 2);
}
#[test]
fn protected_system_parents_do_not_depend_on_profile_location() {
    assert!(
        validate_root(
            "/private/var".as_ref(),
            "/Users/test/.config/dustclean".as_ref()
        )
        .is_err()
    );
}

#[test]
fn duplicate_inside_a_batch_leaves_the_list_unchanged() {
    let (_tmp, root, dir) = setup();
    fs::write(root.join("file"), "sample").unwrap();
    fs::hard_link(root.join("file"), root.join("alias")).unwrap();
    let mut config = Config::default();
    let batch = vec![
        Entry::new(1, root.join("file"), &dir).unwrap(),
        Entry::new(2, root.join("alias"), &dir).unwrap(),
    ];
    assert!(config.insert_entries(batch).is_err());
    assert!(config.entries.is_empty());
}

#[test]
fn prepared_add_cannot_overwrite_a_later_save() {
    let (_tmp, root, dir) = setup();
    let (mut store, mut config) = Store::open(dir.clone()).unwrap();
    store.save(&config).unwrap();
    let mut add = config.clone();
    add.insert_entry(Entry::new(1, root, &dir).unwrap())
        .unwrap();
    let prepared = store.prepare_save(&add).unwrap();
    assert_eq!(Store::open(dir.clone()).unwrap().1, config);
    config.language = Language::Ru;
    store.save(&config).unwrap();
    assert!(store.commit(prepared).is_err());
    assert_eq!(Store::open(dir.clone()).unwrap().1, config);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}
