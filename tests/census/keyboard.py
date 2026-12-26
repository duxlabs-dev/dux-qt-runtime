"""Check actual key delivery independently of QML's activeFocus."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import threading
import time

from run import HERE, command


def instrument(shell):
    for doc, item in (("DCommon/Widgets/DTextField", "textInput"),
                      ("Modules/Notepad/NotepadTextEditor", "textArea")):
        path = shell / (doc + ".qml")
        src = path.read_text()
        marker = "id: " + item + "\n"
        assert src.count(marker) == 1
        path.write_text(src.replace(marker, marker + """
            Connections {
                target: %s
                function onActiveFocusChanged() { console.log("FIELD", target.activeFocus) }
                function onTextChanged() {
                    if (target.activeFocus) console.log("TYPED", target.text.slice(-6))
                }
            }
        """ % item))
    path = shell / "DCommon/Widgets/DTextCursor.qml"
    src = path.read_text()
    assert "id: root" in src
    path.write_text(src.replace("id: root", 'id: root\n    Component.onCompleted: console.log("CURSOR")', 1))


def trial(binary, config, log, wtype):
    # Keep the seat's keyboard capability between wtype clients.
    hold = subprocess.Popen([wtype, "-s", "60000", "-k", "Shift_L"])
    try:
        time.sleep(.25)
        hold.poll()
        if hold.returncode is not None:
            raise RuntimeError("virtual keyboard exited early")
        probe(binary, config, log, wtype)
    finally:
        hold.terminate()
        hold.wait()


def probe(binary, config, log, wtype):
    ready = threading.Event()
    phase = "startup"
    proc = subprocess.Popen([binary, "--no-color", "-p", config], stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, env=dict(os.environ, WAYLAND_DEBUG="client"))

    def drain():
        with open(log, "wb") as out:
            for line in proc.stdout:
                out.write(phase.encode() + b" " + line)
                if b"Configuration Loaded" in line:
                    ready.set()

    reader = threading.Thread(target=drain)
    reader.start()
    try:
        if not ready.wait(45):
            raise RuntimeError(f"startup failed, see {log}")
        time.sleep(4)
        for target in ("notepad", "workspace-rename", "clipboard", "spotlight", "spotlight-bar"):
            phase = target
            ipc = [binary, "ipc", "--pid", str(proc.pid), "call"]
            subprocess.run(ipc + list(command(target, True)), check=True, stdout=subprocess.DEVNULL, timeout=25)
            subprocess.run([wtype, "-d", "55", "abc"], check=True)
            time.sleep(.55)
            if target == "notepad":
                subprocess.run(["swaymsg", "-q", "seat seat0 cursor set 600 360; seat seat0 cursor press button1;"
                                " seat seat0 cursor release button1"], check=True)
                time.sleep(.18)
            subprocess.run([wtype, "-d", "50", "xyz"], check=True)
            time.sleep(.25)
            subprocess.run(ipc + list(command(target, False)), check=True, stdout=subprocess.DEVNULL, timeout=25)
            time.sleep(.7)
    finally:
        proc.terminate()
        try:
            proc.wait(8)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        reader.join()
    lines = Path(log).read_text(errors="replace").splitlines()
    for target in ("notepad", "workspace-rename", "clipboard", "spotlight", "spotlight-bar"):
        group = [s for s in lines if s.startswith(target + " ")]
        down = sum(bool(re.search(r"wl_keyboard[@#]\d+\.key\(.*?, 1\)", s)) for s in group)
        typed = [s.split("qml: TYPED ")[1] for s in group if "qml: TYPED " in s and s.endswith("xyz")]
        cursor = sum("qml: CURSOR" in s for s in group)
        print(target, "key presses received", down, "text", typed, "cursors", cursor, flush=True)


def main():
    import shutil
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--ref", type=Path, default=Path.home() / "dux-rune/ref")
    parser.add_argument("--wtype", type=Path, default=shutil.which("wtype"))
    parser.add_argument("--qt", type=Path, required=True)
    parser.add_argument("--rune", type=Path, required=True)
    args = parser.parse_args()
    if not args.wtype:
        parser.error("provide --wtype or install wtype")
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        shell = Path(tmp) / "shell"
        shutil.copytree(args.ref / "dux-shell/quickshell", shell)
        instrument(shell)
        for name, binary in (("qt", args.qt), ("rune", args.rune)):
            print(name, flush=True)
            with tempfile.TemporaryDirectory() as runtime:
                subprocess.run(["dbus-run-session", "--", "bash", HERE / "session.sh", runtime, "shell",
                                binary.absolute(), shell / "shell.qml", work / f"keys-{name}.log",
                                "keyboard", args.wtype.absolute()], check=True)


if __name__ == "__main__":
    main()
