#!/usr/bin/env python3
"""Replay the same seed on each runtime in a fresh private Sway session."""
import argparse
import json
import os
from pathlib import Path
import random
import shutil
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from soak import APPS
from stage import Program, Stage

ROOT = Path(os.environ.get("DUX_ROOT", Path.home() / "dux-rune"))
TOOLS = Path(os.environ.get("APP_TOOLS", ROOT / "agents/files-run/apps"))
REF = ROOT / "ref"
BACKEND = {"shell": "dms", "calendar": "dcal", "files": "dfiles"}
POPUPS = ("control-center", "dash", "notifications", "settings", "launcher")


def check(program, engine):
    program.check()
    result = subprocess.run([program.options.runtime, "ipc", "--pid", str(program.pid), "show"],
                            capture_output=True, env=program.stage.env, timeout=5)
    result.check_returncode()
    sample = {"pid": program.pid, "ipc_bytes": len(result.stdout), "private_kb": program.private_kb()}
    if engine == "rune" and program.census_path.exists():
        counts = program.census()
        sample.update((key, counts[key]) for key in ("objects", "held", "engines", "threads", "descriptors"))
    print(json.dumps(sample), flush=True)


def theme(app, name, minute):
    if name == "shell":
        app.n = minute
        app.theme()
    else:
        folder = "dfiles" if name == "files" else "dankcal"
        path = app.stage.home / ".config" / folder / "ui-settings.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        data = json.loads(path.read_text()) if path.exists() else {}
        data["themeMode"] = "light" if minute % 2 else "dark"
        path.write_text(json.dumps(data))


def actions(rng):
    x, y = rng.randint(285, 960), rng.randint(160, 610)
    kind = rng.choice(["wheel", "move", "click", "key"])
    # Navigation, Escape and Tab only. Nothing here should confirm a dialog.
    extra = {"wheel": ["wheel", rng.choice([-120, 120])], "move": [], "click": ["click", 272],
             "key": ["key", rng.choice([1, 15, 103, 105, 106, 108, 104, 109])]}[kind]
    layout = ["layout", "us", ",", "sleep", "25"] if kind == "key" else []
    return [*layout, "move", x, y, 1280, 800, *extra]


def drive(opts, stage):
    rng = random.Random(opts.seed)
    stage.env.update(QT_QPA_PLATFORM="wayland", QT_WAYLAND_DISABLE_WINDOWDECORATION="1",
                     LIBGL_ALWAYS_SOFTWARE="1", QSG_RHI_BACKEND="opengl", LP_NUM_THREADS="1")
    stage.env.update(opts.app.environment)
    stage.spawn("seat", [opts.inject, "layout", "us", ",", "sleep", 1000 * (opts.seconds + 300)])
    opts.config = stage.config = stage.dir / "config"
    source = REF / f"dux-{opts.name}" / "quickshell"
    common = source / "DCommon"
    if not (common / "Common").is_dir():
        common = REF / "dux-qml-common/DCommon"
    shutil.copytree(source, stage.config, ignore=lambda path, _: ["DCommon"] if Path(path) == source else [])
    shutil.copytree(common, stage.config / "DCommon")
    app = opts.app(stage)
    app.prepare()
    stage.start_backend()
    app.program = p = Program(stage)
    time.sleep(2)
    check(p, opts.engine)
    start = time.monotonic()
    for tick in range(opts.seconds):
        minute, second = divmod(tick, 60)
        target = POPUPS[minute % len(POPUPS)]
        if second == 0:
            print("minute", minute + 1, flush=True)
            if opts.name == "calendar":
                app.ask("ui.show")
            elif opts.name == "files":
                app.ask("ui.open", path=str(stage.home / f"folder-{minute % 4}"))
            else:
                app.call(target, "open", *(["overview"] if target == "dash" else []))
        elif second == 10:
            stage.swaymsg("output", "*", "resolution", rng.choice(["1440x900", "1360x768", "1280x800"]))
        elif second == 18:
            theme(app, opts.name, minute)
        elif second == 25:
            stage.swaymsg("output", "*", "scale", rng.choice(["1.25", "1.5"]))
        elif second == 38:
            stage.swaymsg("output", "*", "scale", "1")
        elif second == 46 and opts.name == "shell":
            app.call(target, "hide" if target == "control-center" else "close")
        elif second == 48:
            stage.swaymsg("output", "*", "resolution", "1280x800")
        elif second == 50 and minute and minute % 2 == 0:
            # Saving identical bytes may be ignored. Only the disposable copy changes.
            with (stage.config / "shell.qml").open("ab") as entry:
                entry.write(b"\n")
        elif second == 58:
            check(p, opts.engine)
        elif second < 46:
            subprocess.run([opts.inject, *map(str, actions(rng))], env=stage.env, check=True,
                           timeout=5, stderr=subprocess.DEVNULL)
        p.check()
        time.sleep(max(0, start + tick + 1 - time.monotonic()))
    check(p, opts.engine)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engine", choices=("qt", "rune"))
    parser.add_argument("name", choices=BACKEND)
    parser.add_argument("output", type=Path)
    parser.add_argument("--runtime", type=Path)
    parser.add_argument("--seed", type=int, default=241)
    parser.add_argument("--seconds", type=int, default=600)
    parser.add_argument("--sway", type=Path, default="/tmp/qr/wl/usr/bin/sway")
    parser.add_argument("--inject", type=Path, default=TOOLS / "in/release/inject")
    opts = parser.parse_args()
    default = {"qt": REF / "plugins-oracle/build/src/dux-qt-runtime", "rune": Path("target/release/dux-qt-runtime")}
    opts.runtime = (opts.runtime or default[opts.engine]).resolve(strict=True)
    opts.inject = opts.inject.resolve(strict=True)
    opts.app = APPS[opts.name]
    opts.backend = REF / "services-oracle/go" / BACKEND[opts.name]
    opts.gpu = opts.keep = False
    opts.output.mkdir(parents=True, exist_ok=False)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(130))
    with tempfile.TemporaryDirectory(prefix="dux-bench-", dir="/tmp") as opts.stage_root:
        stage = Stage(opts)
        try:
            drive(opts, stage)
        finally:
            try:
                for file in stage.dir.glob("*.log"):
                    shutil.copy(file, opts.output / file.name)
            finally:
                stage.close()


if __name__ == "__main__":
    main()
