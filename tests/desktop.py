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
    for check in (check_folders,):
        with TemporaryDirectory(dir="/private/tmp") as path:
            check(Path(sys.argv[1]).resolve(strict=True), Path(path))
    with TemporaryDirectory(dir="/private/tmp") as path:
        check_escape(Path(sys.argv[1]).resolve(strict=True), Path(path))
    with TemporaryDirectory(dir="/private/tmp") as path:
        check_pip_selection(Path(sys.argv[1]).resolve(strict=True), Path(path))
    with TemporaryDirectory(dir="/private/tmp") as path:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(path))
