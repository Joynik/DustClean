"""Exercise a driver build on macOS. Only files created in this test are eligible."""

import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import time


def driver(app):
    def send(command):
        print(command, file=app.stdin, flush=True)
        reply = json.loads(app.stdout.readline())
        if not reply["ok"]:
            raise RuntimeError(reply)
        return reply

    def until(condition):
        deadline = time.monotonic() + 10
        while not condition():
            if time.monotonic() > deadline:
                raise TimeoutError(condition)
            send("wait 50")

    def click(label):
        until(lambda: any(e["label"] == label and e["visible"] and not e["disabled"]
                          for e in send("find role:button")["elements"]))
        send(f'click "label:{label}"')

    return send, until, click


def check_escape(binary, root):
    profile = root / "profile"
    profile.mkdir()
    sample = root / "sample"
    sample.write_text("keep")
    (profile / "config.toml").write_text(f"""
version = 1
preview = false
permanent = true
[[entries]]
id = 1
name = "Sample"
path = "{sample}"
directory = false
""")
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(profile))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            click("Delete permanently")
            until(lambda: any(e["label"] == "Cancel" for e in send("find role:button")["elements"]))
            send("key escape")
            click("Preview…")
            until(lambda: len(send("windows")["windows"]) == 2)
            send('target "DustClean — Preview"')
            click("Sort by path")
            send("key escape")
            assert len(send("windows")["windows"]) == 2
            send("key escape")
            until(lambda: len(send("windows")["windows"]) == 1)
        finally:
            send("quit")
    assert sample.read_text() == "keep"
    print("Escape handling passed")


def check_pip_selection(binary, root):
    profile = root / "profile"
    mock = profile / "bin"
    mock.mkdir(parents=True)
    config = profile / "config.toml"
    config.write_text('version = 1\n[tools]\nselected = ["pip"]\n[tools.options.pip]\nenabled = true\n')
    for minor in (13, 14):
        program = mock / f"python3.{minor}"
        program.write_text(f"""#!/bin/sh
case "$*" in
    --version) echo 'Python 3.{minor}.1';;
    '-m pip --version') echo pip;;
    '-m pip cache --help') echo purge;;
    *) exit 1;;
esac
""")
        program.chmod(0o700)
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(profile))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            click("Tools")
            click("pip")
            op = '"label:Interpreter package cache"'
            send(f"click {op}")
            assert not send(f"find {op}")["elements"][0]["checked"]
            click("Settings · pip")
            click(f"Python 3.14.1 · {mock}/python3.14")
            click("Done")
            assert "python3.14" in config.read_text()
            assert not send(f"find {op}")["elements"][0]["checked"], "pip re-enabled after switching Python"
        finally:
            send("quit")
    print("Python session selection passed")


def check_progressive_tools(binary, root):
    mock = root / "bin"
    mock.mkdir()
    (root / "config.toml").write_text('version = 1\n[tools]\nhidden = ["uv"]\n')
    release = root / "release"
    docker = mock / "docker"
    docker.write_text(f"""#!/bin/sh
echo start >> "{root}/starts"
while [ ! -f "{release}" ]; do sleep 0.05; done
exit 1
""")
    npm = mock / "npm"
    npm.write_text(f"""#!/bin/sh
case "$*" in
    --version) echo '11.0.0';;
    'cache --help') echo help >> "{root}/help"; echo 'clean npx rm';;
    *) exit 1;;
esac
""")
    for program in (docker, npm):
        program.chmod(0o700)
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(root), HOME=str(root))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)

        def buttons():
            return {e["label"]: e for e in send("find role:button")["elements"] if e["visible"]}

        try:
            click("Tools")
            until(lambda: (root / "starts").exists())
            rows = buttons()
            assert "Docker" in rows and "npm" in rows, "Blank while Docker is being checked"
            assert "uv" not in rows
            assert rows["Rescan"]["disabled"] and rows["Preview…"]["disabled"]
            click("npm")
            until(lambda: any(label.startswith("Clean · ") and not button["disabled"]
                              for label, button in buttons().items()))
            assert (root / "help").read_text().splitlines() == ["help"]
            click("Folders")
            click("Tools")
            assert buttons()["Rescan"]["disabled"]
            release.touch()
            until(lambda: not buttons()["Rescan"]["disabled"])
            assert "Docker" not in buttons() and "npm" in buttons()
            assert (root / "starts").read_text().splitlines() == ["start"]
        finally:
            release.touch()
            send("quit")
    print("Progressive tool discovery passed")


def check_reset_during_detection(binary, root):
    mock = root / "bin"
    mock.mkdir()
    release = root / "release"
    docker = mock / "docker"
    docker.write_text(f"""#!/bin/sh
touch "{root}/waiting"
while [ ! -f "{release}" ]; do sleep 0.05; done
touch "{root}/returned"
exit 1
""")
    npm = mock / "npm"
    npm.write_text('#!/bin/sh\necho "11.0.0 clean"\n')
    for exe in (docker, npm):
        exe.chmod(0o700)
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(root), HOME=str(root))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            click("Tools")
            until(lambda: (root / "waiting").exists())
            click("npm")
            click("Settings")
            send("scroll 500 350 0 -800")
            click("Reset…")
            click("Apply settings")
            release.touch()
            until(lambda: (root / "returned").exists())
            send("wait 300")
            click("Tools")
            until(lambda: not send("find id:detect")["elements"][0]["disabled"])
            assert send("find label:npm")["elements"], "Reset lost completed tools"
            assert send("find id:inspect")["elements"][0]["disabled"], "Empty preview"
            click("npm")
            send('click "label:Package cache"')
            assert send("find id:clean-npm")["elements"][0]["disabled"], "Empty tool command"
        finally:
            release.touch()
            send("quit")
    print("Reset during tool discovery passed")


def check_tool_controls(binary, root):
    mock = root / "bin"
    mock.mkdir()
    config = root / "config.toml"
    config.write_text('version = 1\n[tools]\nselected = ["npm"]\n[tools.options.npx]\nenabled = true\n')
    for name, output in [("npm", "11.0.0 clean"), ("mise", "mise 2026.1 cache")]:
        program = mock / name
        program.write_text(f'#!/bin/sh\necho "{output}"\n')
        program.chmod(0o700)
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="1016x700",
               DUSTCLEAN_CONFIG_DIR=str(root), HOME=str(root))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            click("Tools")
            click("npm")
            op = '"label:Entire npx cache"'
            assert send(f"find {op}")["elements"][0]["checked"]
            send(f"click {op}")
            box = send(f"find {op}")["elements"][0]
            assert not box["checked"] and box["disabled"]
            click("Preview…")
            click("Cancel")
            click("Settings · mise")
            click("Custom…")
            send("type 17")
            click("Done")
            until(lambda: "days = 17" in config.read_text())
            click("Rescan")
            until(lambda: not send("find id:detect")["elements"][0]["disabled"])
            assert not send(f"find {op}")["elements"][0]["checked"]
        finally:
            send("quit")
    print("Tool selection and pending input passed")


def check_review_additions(binary, root):
    profile = root / "profile"
    profile.mkdir()
    folder = root / "Build"
    folder.mkdir()
    (folder / "a").write_text("remove")
    (folder / "b").write_text("old")
    (folder / "c").write_text("old")
    (folder / "d").mkdir()
    (folder / "d" / "kept").write_text("keep")
    (profile / "config.toml").write_text(f"""
version = 1
permanent = true
[[entries]]
id = 1
name = "Build"
path = "{folder}"
directory = true
keep = ["*.keep"]
""")
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="1016x700",
               DUSTCLEAN_CONFIG_DIR=str(profile), HOME=str(root))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            until(lambda: any(not e["disabled"] for e in send("find id:rescan")["elements"]))
            (folder / "e").write_text("before preview")
            click("Preview…")
            until(lambda: len(send("windows")["windows"]) == 2)
            send('target "DustClean — Preview"')
            until(lambda: len(send("find role:checkbox")["elements"]) == 6)
            send("click role:checkbox nth=3")
            (folder / "d" / "later").write_text("keep subtree")
            (folder / "b").write_text("changed")
            (folder / "c").write_text("changed")
            (folder / "new.keep").write_text("keep rule")
            (folder / "late").write_text("after preview")
            click("Delete permanently")
            until(lambda: len(send("windows")["windows"]) == 1)
            send("target DustClean")
            until(lambda: send("find id:done")["elements"])
            assert not (folder / "late").exists(), "New file survived preview"
            assert not (folder / "e").exists()
            assert not (folder / "a").exists()
            assert (folder / "new.keep").read_text() == "keep rule"
            assert sorted(f.name for f in (folder / "d").iterdir()) == ["kept", "later"]
            for name in ["b", "c"]:
                assert (folder / name).read_text() == "changed"
            for page in ["result", "history"]:
                group = 'find "label:File or folder changed · 2"'
                assert not send(group)["elements"][0]["expanded"]
                assert all(e["value"] != str(folder / "b") for e in send("find role:label")["elements"])
                click("File or folder changed · 2")
                assert send(group)["elements"][0]["expanded"]
                shown = {e["value"] for e in send("find role:label")["elements"]}
                assert {str(folder / "b"), str(folder / "c")} <= shown
                click("File or folder changed · 2")
                assert not send(group)["elements"][0]["expanded"]
                if page == "result":
                    click("Done")
                    click("History")
        finally:
            send("quit")
    print("New files, review exclusions and grouped skips passed")


def check_cleanup_refresh(binary, root):
    profile = root / "profile"
    profile.mkdir()
    sample = root / "Sample"
    sample.write_text("temporary")
    folder = root / "Build"
    folder.mkdir()
    (folder / "cache").write_bytes(b"x" * 41)
    (folder / "kept").write_bytes(b"keep")
    other = root / "Other"
    other.mkdir()
    (profile / "config.toml").write_text(f"""
version = 1
permanent = true
preview = false
consent = true
[[entries]]
id = 1
name = "Sample"
path = "{sample}"
directory = false
[[entries]]
id = 2
name = "Other"
path = "{other}"
directory = true
selected = false
[[entries]]
id = 3
name = "Build"
path = "{folder}"
directory = true
keep = ["kept"]
""")
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="1016x700",
               DUSTCLEAN_CONFIG_DIR=str(profile), HOME=str(root))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            until(lambda: any(not e["disabled"] for e in send("find id:clean")["elements"]))
            assert send("find id:inventory-total")["elements"][0]["value"] == "54 B total"
            other.rename(root / "Moved")
            click("Delete permanently")
            click("Done")
            assert not sample.exists()
            until(lambda: any(not e["disabled"] for e in send("find id:rescan")["elements"]))
            assert send("find id:inventory-total")["elements"][0]["value"] == "4 B total"
            assert (folder / "kept").read_bytes() == b"keep"
            assert not (folder / "cache").exists()
            assert send('find "label:Folder or file · Sample"')["elements"][0]["disabled"], "Stale file after cleanup"
            assert not send('find "label:Folder or file · Other"')["elements"][0]["disabled"], "Unrelated folder rescanned"
        finally:
            send("quit")
    print("Post-cleanup refresh passed")


def check_access_denial(binary, root):
    profile = root / "profile"
    profile.mkdir()
    folder = root / "Restricted"
    folder.mkdir()
    for name in ("a", "b"):
        (folder / name).write_text("keep")
    (profile / "config.toml").write_text(f"""
version = 1
permanent = true
preview = false
consent = true
[[entries]]
id = 1
name = "Restricted"
path = "{folder}"
directory = true
""")
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(profile), HOME=str(root))
    folder.chmod(0o555)
    try:
        with subprocess.Popen([binary], cwd=root, env=env, text=True,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
            send, until, click = driver(app)
            try:
                click("Delete permanently")
                until(lambda: send("find id:allow-once")["elements"] or send("find id:done")["elements"])
                assert send("find id:allow-once")["elements"], "First permission error did not pause cleanup"
                assert not (profile / "history.json").exists()
                send("click id:skip-admin")
                click("Done")
                summary = json.loads((profile / "history.json").read_text())[0]
                assert summary["processed"] == summary["failed"] == 2
                assert sorted(p.name for p in folder.iterdir()) == ["a", "b"]
            finally:
                send("quit")
    finally:
        folder.chmod(0o755)
    print("First access denial and continue without authorization passed")


def check_incremental_add(binary, root):
    profile = root / "profile"
    profile.mkdir()
    first = root / "First"
    first.mkdir()
    (first / "sample").write_text("old")
    (root / "Second").mkdir()
    (profile / "config.toml").write_text(f"""
version = 1
[[entries]]
id = 1
name = "First"
path = "{first}"
directory = true
""")
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="1016x700",
               DUSTCLEAN_CONFIG_DIR=str(profile), HOME=str(root))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)

        def ready(name):
            rows = send(f'find "label:Folder or file · {name}"')["elements"]
            return rows and not rows[0]["disabled"]

        try:
            until(lambda: ready("First"))
            # A second inventory of First would now mark it as missing.
            first.rename(root / "Moved")
            send("click id:add-options")
            send('click "label:Enter path…"')
            send("wait 300")
            send("type ~/Second")
            send("key enter")
            until(lambda: ready("Second"))
            until(lambda: not send("find id:rescan")["elements"][0]["disabled"])
            assert ready("First"), "Adding Second rescanned First"
            send("click id:rescan")
            until(lambda: not ready("First") and ready("Second"))
        finally:
            send("quit")
    print("Incremental folder scan and manual refresh passed")


def check_folders(binary, root):
    import tomllib

    profile = root / "profile"
    profile.mkdir()
    config = profile / "config.toml"
    for name in ("One", "Two", "Three"):
        (root / name).mkdir()
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="1016x700",
               DUSTCLEAN_CONFIG_DIR=str(profile), HOME=str(root))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)

        def items():
            return [(e["name"], e.get("group")) for e in tomllib.loads(
                config.read_text())["entries"]]

        try:
            until(lambda: send("find id:add-options")["elements"])
            for name in ("One", "Two", "Three"):
                send("click id:add-options")
                send('click "label:Enter path…"')
                send("wait 300")
                send(f"type ~/{name}")
                send("key enter")
                until(lambda: config.exists() and name in config.read_text())
                send("wait 350")
            click("New group")
            send("wait 300")
            send("type Project")
            click("Create")
            until(lambda: "Project" in config.read_text())
            send("wait 350")
            click("Sort by name")
            click("Sort by size")
            click("Manual order")
            assert items() == [("One", None), ("Two", None), ("Three", None)]
            # Drop on the group, then immediately before and after a member.
            send("drag 380 332 380 464 duration=300")
            assert items() == [("One", None), ("Three", None), ("Two", 1)]
            send("drag 380 266 380 445 duration=300")
            assert items() == [("Three", None), ("One", 1), ("Two", 1)]
            send("drag 380 266 380 420 duration=300")
            assert items() == [("One", 1), ("Three", 1), ("Two", 1)]
            send("drag 380 398 380 215 duration=300")
            assert items() == [("One", 1), ("Two", 1), ("Three", None)]
            click("New group")
            send("wait 300")
            send("type Project")
            click("Create")
            send("wait 300")
            click("Cancel")
            assert len(tomllib.loads(config.read_text())["groups"]) == 1
        finally:
            send("quit")
    print("Folder dialogs and insertion passed")


def check_navigation(binary, root):
    profile = root / "profile"
    profile.mkdir()
    (profile / "config.toml").write_text('version = 1\nsidebar = 248\n')
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(profile))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            click("Settings")
            for action in ("Done", "Back", "escape"):
                send("scroll 490 390 0 -800")
                click("Tool settings")
                if action == "escape":
                    send("key escape")
                else:
                    click(action)
                send("wait 120")
                assert any(e["label"] in ("English", "Import") for e in
                           send("find role:button")["elements"]), "Left Settings"
        finally:
            send("quit")
    print("Settings navigation passed")


def check_gradle(binary, root):
    cache = root / ".gradle/wrapper/dists/gradle-9.6.0-bin/local"
    install = cache / "gradle-9.6.0"
    (install / "bin").mkdir(parents=True)
    (install / "lib").mkdir()
    (install / "lib/gradle-launcher-9.6.0.jar").touch()
    (cache / "gradle-9.6.0-bin.zip.ok").touch()
    program = install / "bin/gradle"
    program.write_text(f'#!/bin/sh\ntouch "{root}/unexpected"\n')
    program.chmod(0o700)
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(root), HOME=str(root), GRADLE_USER_HOME=str(root / ".gradle"))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)
        try:
            click("Tools")
            click("Gradle")
            assert not (root / "unexpected").exists()
            click("Settings · Gradle")
            click("Back")
            click("Settings · Gradle")
            click("Done")
            click("Gradle")
        finally:
            send("quit")
    print("Gradle wrapper detection passed")


def exercise(binary, root):
    profile = root / "profile"
    mock = profile / "bin"
    mock.mkdir(parents=True)
    folder = root / "samples"
    (folder / "nested").mkdir(parents=True)
    (folder / "keep").write_text("protected")
    (folder / "nested" / "cache").write_text("sample")
    config = profile / "config.toml"
    config.write_text(f"""
version = 1
permanent = true

[[entries]]
id = 1
name = "Synthetic files"
path = "{folder}"
directory = true
keep = ["keep"]

[tools]
selected = ["mise"]
[tools.options.mise_all]
enabled = true
""")
    release = mock / "release"
    program = mock / "mise"
    program.write_text("""#!/bin/sh
case "$*" in
    --version) echo 'mise 2026.1.1';;
    *--help) echo 'cache --dry-run';;
    *--dry-run) echo 'estimate';;
    'cache prune')
        if [ ! -f "$(dirname "$0")/failed-prune" ]; then
            touch "$(dirname "$0")/failed-prune"
            exit 1
        fi
        touch "$(dirname "$0")/running"
        while [ ! -f "$(dirname "$0")/release" ]; do sleep 0.05; done
        echo 'Synthetic success';;
    'cache clear')
        if [ ! -f "$(dirname "$0")/failed-clear" ]; then
            touch "$(dirname "$0")/failed-clear"
            exit 1
        fi
        touch "$(dirname "$0")/unexpected";;
    *) exit 1;;
esac
""")
    program.chmod(0o700)
    env = dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="820x540",
               DUSTCLEAN_CONFIG_DIR=str(profile))
    with subprocess.Popen([binary], cwd=root, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        send, until, click = driver(app)

        try:
            click("Preview…")
            until(lambda: len(send("windows")["windows"]) == 2)
            send('target "DustClean — Preview"')
            click("Excluded")
            click("To remove")
            click("Delete permanently")
            until(lambda: len(send("windows")["windows"]) == 1)
            send("target DustClean")
            click("Done")
            assert (folder / "keep").read_text() == "protected"
            assert not (folder / "nested").exists()
            click("Settings")
            click("Русский")
            click("Українська")
            click("English")
            click("Tools")
            click("mise")
            click("Preview…")
            click("Clean")
            click("Retry failed items")
            click("Clean")
            until(lambda: (mock / "running").exists())
            send("key cmd-w")
            click("Continue cleaning")
            send("key cmd-q")
            click("Stop and close")
            release.touch()
            assert app.wait(timeout=10) == 0
        finally:
            release.touch()
            if app.poll() is None:
                send("quit")
    rows = json.loads((profile / "history.json").read_text())
    assert len(rows) == 3 and rows[2]["deleted"] == 6
    assert rows[1]["processed"] == 2 and rows[1]["failed"] == 2
    assert rows[0]["stopped"] and rows[0]["processed"] == 1
    assert "Synthetic success" not in str(rows)
    assert not (mock / "unexpected").exists()
    print("Desktop flows passed")


if __name__ == "__main__":
    for check in (check_tool_controls, check_reset_during_detection, check_progressive_tools,
                  check_navigation, check_gradle, check_folders, check_incremental_add,
                  check_cleanup_refresh, check_access_denial, check_review_additions):
        with TemporaryDirectory(dir="/private/tmp") as path:
            check(Path(sys.argv[1]).resolve(strict=True), Path(path))
    with TemporaryDirectory(dir="/private/tmp") as path:
        check_escape(Path(sys.argv[1]).resolve(strict=True), Path(path))
    with TemporaryDirectory(dir="/private/tmp") as path:
        check_pip_selection(Path(sys.argv[1]).resolve(strict=True), Path(path))
    with TemporaryDirectory(dir="/private/tmp") as path:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(path))
