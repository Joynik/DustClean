use super::*;
use std::{
    fs,
    os::unix::{fs::PermissionsExt, net::UnixListener},
};
use tempfile::TempDir;
fn fake(body: &str) -> (TempDir, Tool) {
    let tmp = tempfile::tempdir_in("/private/tmp").unwrap();
    let path = tmp.path().join("fake");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    let bin = Binary::open(path).unwrap();
    let flags = "--dry-run --verbose --manifest-path --all --max-age --prune --filter --mirror";
    (
        tmp,
        Tool {
            bin,
            version: "4.0".into(),
            help: CATALOG
                .iter()
                .map(|op| (op.id, flags.to_string()))
                .collect(),
            engine: None,
            interpreters: vec![],
            repositories: vec!["pypi".into()],
        },
    )
}
fn build(t: &Tool, id: Op, o: &Options) -> Result<Command> {
    compose(t, CATALOG.iter().find(|op| op.id == id).unwrap(), o)
}
#[test]
fn package_options_and_capabilities_are_explicit() {
    let (_tmp, mut t) = fake("echo ok");
    let age = Options {
        days: Some(30),
        ..Default::default()
    };
    assert_eq!(
        build(&t, Brew, &age).unwrap().dry.unwrap(),
        ["cleanup", "--prune=30", "--dry-run"]
    );
    assert_eq!(
        build(&t, Bun, &age).unwrap().args,
        ["pm", "cache", "prune", "--max-age", "30"]
    );
    assert!(build(&t, GoBuild, &age).is_err());
    t.help.insert(Bun, "prune".into());
    assert!(build(&t, Bun, &age).is_err());
    assert_eq!(
        build(&t, Npx, &Options::default()).unwrap().dry.unwrap(),
        ["cache", "npx", "ls"]
    );
    assert_eq!(
        build(&t, Pip, &Options::default()).unwrap().args,
        ["-m", "pip", "cache", "purge"]
    );
    assert!(build(&t, Poetry, &Options::default()).is_err());
    let mut o = Options {
        value: "pypi".into(),
        ..Default::default()
    };
    assert_eq!(
        build(&t, Poetry, &o).unwrap().args,
        ["cache", "clear", "pypi", "--all", "--no-interaction"]
    );
    o.value = "classic".into();
    assert!(build(&t, Yarn, &o).is_err());
    t.version = "1.22".into();
    assert_eq!(build(&t, Yarn, &o).unwrap().args, ["cache", "clean"]);
}
#[test]
fn project_and_scheme_are_single_arguments_and_replacements_are_skipped() {
    let (tmp, t) = fake("printf '<%s>\\n' \"$@\"");
    let path = tmp.path().join("A B.xcworkspace");
    fs::create_dir(&path).unwrap();
    let opts = Options {
        project: Some(path.clone()),
        value: "Debug; $HOME".into(),
        ..Default::default()
    };
    let cmd = build(&t, Xcode, &opts).unwrap();
    assert_eq!(cmd.cwd(), tmp.path());
    assert_eq!(cmd.args[3], "Debug; $HOME");
    let review = prepare(vec![cmd], true).unwrap();
    let (s, _, output) = execute(review.commands.clone(), &Control::default());
    assert_eq!(s.failed, 0);
    assert!(output.contains("<Debug; $HOME>"));
    fs::rename(&path, tmp.path().join("old")).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(execute(review.commands, &Control::default()).0.skipped, 1);
    for op in [Cargo, Swift, Gradle, Flutter, Maven, MavenDeps] {
        assert!(build(&t, op, &Options::default()).is_err())
    }
}
#[test]
fn dry_run_is_distinct_and_cancelled_work_never_starts() {
    let (tmp, t) = fake("echo \"$* / $MISE_CACHE_PRUNE_AGE\"; echo 'token=hidden'");
    let cmd = build(
        &t,
        Mise,
        &Options {
            days: Some(7),
            ..Default::default()
        },
    )
    .unwrap();
    let review = prepare(vec![cmd], true).unwrap();
    assert!(review.inspection.contains("cache prune --dry-run / 7"));
    let (summary, _, output) = execute(review.commands.clone(), &Control::default());
    assert!(output.contains("cache prune / 7"));
    assert!(!output.contains("hidden"));
    assert!(
        !serde_json::to_string(&summary)
            .unwrap()
            .contains("cache prune / 7")
    );
    let control = Control::default();
    control.stop();
    assert_eq!(execute(review.commands.clone(), &control).0.processed, 0);
    fs::rename(&t.bin.path, tmp.path().join("old")).unwrap();
    fs::write(&t.bin.path, "different").unwrap();
    assert_eq!(execute(review.commands, &Control::default()).0.failed, 1);
}
#[test]
fn only_previously_selected_unused_unchanged_volumes_can_run() {
    let (tmp, mut tool) = fake(
        r#"
d=$(dirname "$0")
case "$1" in
context) echo "unix://$d/.docker/run/docker.sock"; exit 0;;
esac
[ "$1" = "--host" ] && [ "$2" = "unix://$d/.docker/run/docker.sock" ] || exit 1
case "$3 $4" in
"info --format") cat "$d/engine";;
"volume ls") cat "$d/unused";;
"volume inspect") cat "$d/$7";;
"volume rm") echo "$5" >> "$d/removed";;
*) exit 2;;
esac"#,
    );
    let d = tmp.path();
    fs::create_dir_all(d.join(".docker/run")).unwrap();
    let _socket = UnixListener::bind(d.join(".docker/run/docker.sock")).unwrap();
    fs::write(d.join("engine"), "local").unwrap();
    fs::write(d.join("unused"), "first\nsecond\nthird\n").unwrap();
    let put = |name: &str, created: &str| {
        fs::write(d.join(name),serde_json::json!({"Name":name,"CreatedAt":created,"Driver":"local","Scope":"local","Options":null,"Mountpoint":format!("/var/lib/docker/volumes/{name}/_data")}).to_string()).unwrap()
    };
    for name in ["first", "second", "third", "fourth"] {
        put(name, "old")
    }
    tool.engine = Some(Engine::at_home(&tool.bin, d).unwrap());
    let img = build(
        &tool,
        Images,
        &Options {
            all: true,
            days: Some(30),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        img.args[2..],
        ["image", "prune", "-f", "-a", "--filter", "until=720h"]
    );
    let review = prepare(
        vec![build(&tool, Volumes, &Options::default()).unwrap()],
        true,
    )
    .unwrap();
    assert_eq!(review.commands.len(), 3);
    fs::write(d.join("unused"), "first\nsecond\nfourth\n").unwrap();
    let retry = prepare(vec![review.commands[0].clone()], true).unwrap();
    assert!(retry.volumes);
    assert_eq!(retry.commands.len(), 1);
    assert_eq!(retry.commands[0].volume(), Some("first"));
    assert_eq!(retry.commands[0].args, review.commands[0].args);
    put("second", "new");
    let (s, _, _) = execute(review.commands, &Control::default());
    assert_eq!((s.skipped, s.failed), (2, 0));
    assert_eq!(fs::read_to_string(d.join("removed")).unwrap(), "first\n");
    fs::write(d.join("engine"), "other").unwrap();
    assert_eq!(execute(vec![img], &Control::default()).0.skipped, 1);
}
#[test]
fn imported_settings_cannot_introduce_programs_or_commands() {
    for invalid in [
        "[options.npm]\ncommand='custom'",
        "[options.other]\nenabled=true",
        "[options.go_build]\ndays=2",
        "[options.brew]\ndays=0",
    ] {
        assert!(
            toml::from_str::<Settings>(invalid).is_err()
                || toml::from_str::<Settings>(invalid)
                    .unwrap()
                    .validate()
                    .is_err()
        )
    }
    let mut settings = Settings::default();
    settings.options.insert(
        Mise,
        Options {
            days: Some(60),
            ..Default::default()
        },
    );
    assert_eq!(
        toml::from_str::<Settings>(&toml::to_string(&settings).unwrap()).unwrap(),
        settings
    );
}

fn execute(commands: Vec<Command>, control: &Control) -> (Summary, Vec<Command>, String) {
    execute_checked(commands, control, || true)
}

#[test]
fn every_catalog_entry_requires_a_capability_and_produces_only_approved_arguments() {
    let (_tmp, mut t) = fake("echo ok");
    for op in CATALOG.iter().filter(|o| o.tool != "Docker") {
        let mut opts = Options::default();
        if op.project("project") {
            opts.project = Some(PathBuf::from("/private/tmp/work"))
        }
        match op.id {
            Xcode => {
                opts.project = Some(PathBuf::from("/private/tmp/work.xcodeproj"));
                opts.value = "Test".into()
            }
            Yarn => opts.value = "mirror".into(),
            Poetry => opts.value = "pypi".into(),
            _ => (),
        }
        let cmd = compose(&t, op, &opts).unwrap();
        assert!(cmd.args.iter().all(|arg| !arg.contains(';')));
        t.help.remove(&op.id);
        assert!(compose(&t, op, &opts).is_err());
    }
}
#[test]
fn changed_settings_skip_commands_and_output_is_bounded() {
    let (_tmp, t) = fake("yes x | head -c 190000");
    let cmd = build(&t, Npm, &Options::default()).unwrap();
    let (summary, _, output) = execute_checked(vec![cmd.clone()], &Control::default(), || false);
    assert_eq!(summary.skipped, 1);
    assert!(output.is_empty());
    let (summary, _, output) = execute(vec![cmd], &Control::default());
    assert_eq!(summary.failed, 0);
    assert!(output.len() < 132000 && output.ends_with("[...]\n"));
}

#[test]
fn history_records_only_docker_reclamation_sizes() {
    let (_tmp, tool) = fake(
        "echo 'Total: private text'; echo 'Total reclaimed space: 42.5MB'; echo 'Total: 8MB private'",
    );
    let cmd = build(&tool, Npm, &Options::default()).unwrap();
    let mut docker = cmd.clone();
    docker.tool = "Docker";
    docker.op = Images;
    let (s, _, output) = execute(vec![cmd, docker], &Control::default());
    assert!(output.contains("private text"));
    assert_eq!(s.reclaimed, ["42.5MB"]);
}

#[test]
fn pip_never_falls_back_when_the_chosen_interpreter_is_missing() {
    let (_tmp, tool) = fake("echo ok");
    let settings = Options {
        value: "/missing/python3.14".into(),
        ..Default::default()
    };
    assert!(build(&tool, Pip, &settings).is_err());
}

#[test]
fn pip_selects_versioned_binaries_and_skips_aliases_and_unavailable_pip() {
    let dir = tempfile::tempdir_in("/private/tmp").unwrap();
    let root = dir.path();
    for minor in 12..=15 {
        let file = root.join(format!("python3.{minor}"));
        fs::write(
            &file,
            format!(
                r#"#!/bin/sh
case "$*" in
--version) echo 'Python 3.{minor}.1' ;;
"-m pip --version") test {minor} != 12 ;;
"-m pip cache --help") echo purge ;;
"-m pip cache info") echo 'preview {minor}' ;;
"-m pip cache purge") echo 'clean {minor}' ;;
*) exit 1 ;;
esac
"#
            ),
        )
        .unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::os::unix::fs::symlink("python3.15", root.join("python3")).unwrap();
    let op = CATALOG.iter().find(|o| o.id == Pip).unwrap();
    let tool = python::discover(op, vec![root.to_owned()]).unwrap();
    assert_eq!(tool.interpreters.len(), 3);
    assert_eq!(tool.path(), root.join("python3.15"));
    let opts = Options {
        value: root.join("python3.14").display().to_string(),
        ..Default::default()
    };
    let cmd = build(&tool, Pip, &opts).unwrap();
    assert!(cmd.display().contains("python3.14 -m pip cache purge"));
    let plan = prepare(vec![cmd], true).unwrap();
    assert!(plan.inspection.contains("preview 14"));
    let (s, _, out) = execute(plan.commands, &Control::default());
    assert_eq!(s.failed, 0);
    assert!(out.contains("clean 14"));
}

#[test]
fn pip_prefers_the_existing_python3_over_an_earlier_versioned_binary() {
    let dir = tempfile::tempdir_in("/private/tmp").unwrap();
    let dirs = [dir.path().join("first"), dir.path().join("second")];
    for (i, name) in ["python3.12", "python3"].iter().enumerate() {
        fs::create_dir(&dirs[i]).unwrap();
        let path = dirs[i].join(name);
        fs::write(
            &path,
            format!(
                r#"#!/bin/sh
case "$*" in
--version) echo 'Python 3.{}.1' ;;
"-m pip --version") echo pip ;;
"-m pip cache --help") echo purge ;;
*) exit 1 ;;
esac
"#,
                12 + i
            ),
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let op = CATALOG.iter().find(|op| op.id == Pip).unwrap();
    let tool = python::discover(op, dirs.to_vec()).unwrap();
    assert_eq!(
        tool.interpreter("").unwrap().path(),
        dirs[1].join("python3")
    );
}

#[test]
fn gradle_uses_only_complete_distributions_in_numeric_order() {
    let tmp = tempfile::tempdir_in("/private/tmp").unwrap();
    for v in ["9.9", "9.10", "10.1", "11.0"] {
        let hash = tmp.path().join(format!("gradle-{v}-all/hash"));
        let install = hash.join(format!("gradle-{v}"));
        fs::create_dir_all(install.join("bin")).unwrap();
        fs::create_dir_all(install.join("lib")).unwrap();
        fs::write(install.join(format!("lib/gradle-launcher-{v}.jar")), b"").unwrap();
        let bin = install.join("bin/gradle");
        if v == "11.0" {
            std::os::unix::fs::symlink("/bin/echo", &bin).unwrap();
        } else {
            fs::write(&bin, b"#!/bin/sh\nexit 1").unwrap();
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
        }
        if v != "10.1" {
            fs::write(hash.join(format!("gradle-{v}-all.zip.ok")), b"").unwrap();
        }
    }
    let (bin, label) = gradle::cached(tmp.path()).unwrap();
    assert_eq!(label, "Gradle 9.10 · Wrapper");
    let (_tmp, mut tool) = fake("exit 1");
    tool.bin = bin;
    let mut opts = Options {
        project: Some(tmp.path().into()),
        ..Default::default()
    };
    assert!(build(&tool, Gradle, &opts).is_err());
    opts.value = "/another/gradle".into();
    assert!(build(&tool, Gradle, &opts).is_err());
    opts.value = tool.path().display().to_string();
    assert!(build(&tool, Gradle, &opts).is_err());
    opts.value = tool.gradle_selection().unwrap().to_owned();
    let cmd = build(&tool, Gradle, &opts).unwrap();
    assert_eq!(cmd.args, ["clean"]);
    assert_eq!(cmd.cwd(), tmp.path());
    let launcher = tmp
        .path()
        .join("gradle-9.10-all/hash/gradle-9.10/lib/gradle-launcher-9.10.jar");
    for file in [launcher, tool.path().to_owned()] {
        let plan = prepare(vec![build(&tool, Gradle, &opts).unwrap()], true).unwrap();
        let replacement = file.with_extension("new");
        fs::write(&replacement, b"#!/bin/sh\nexit 0").unwrap();
        fs::set_permissions(&replacement, fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(replacement, file).unwrap();
        let (report, _, _) = execute(plan.commands, &Control::default());
        assert_eq!(report.skipped, 1);
        tool.bin = gradle::cached(tmp.path()).unwrap().0;
        assert!(build(&tool, Gradle, &opts).is_err());
        opts.value = tool.gradle_selection().unwrap().to_owned();
    }
}

#[test]
fn stop_during_validation_prevents_command_start() {
    let (_tmp, t) = fake("echo unexpected");
    let cmd = build(&t, Npm, &Options::default()).unwrap();
    let control = Control::default();
    let (s, retry, output) = execute_checked(vec![cmd], &control, || {
        control.stop();
        true
    });
    assert!(s.stopped);
    assert_eq!(s.processed, 0);
    assert!(retry.is_empty() && output.is_empty());
}

#[test]
fn copied_command_preserves_the_project_directory() {
    let (tmp, t) = fake("exit 0");
    let folder = tmp.path().join("Project $one");
    fs::create_dir(&folder).unwrap();
    let cmd = build(
        &t,
        Maven,
        &Options {
            project: Some(folder.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        cmd.display(),
        format!(
            "(cd -- '{}' && {} clean)",
            folder.display(),
            t.path().display()
        )
    );
}
