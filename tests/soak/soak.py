#!/usr/bin/env python3
"""soak.py APP CONFIG : does over and over what happens to a desktop program in weeks, and says what of it grows.

See README.md.
"""
import argparse
import json
import os
import shutil
import signal
import socket
import struct
import subprocess
import sys
import time
import zlib
from pathlib import Path

sys.dont_write_bytecode = True
from stage import Program, Stage, parse, wait

# What one more of on every round is a leak, and what only grows in larger steps.
COUNTS = ["engines", "objects", "held", "bindings", "connections", "timers", "descriptors", "watches", "threads"]
SIZES = ["js_bytes", "heap_bytes", "private_kb"]


def picture(path, n, side=256):
    """A PNG no two of which are the same."""
    rows = b"".join(b"\0" + bytes(c for x in range(side) for c in ((x + n * 37) % 256, (y + n * 11) % 256, n % 256))
                    for y in range(side))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    head = struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 1))
                     + chunk(b"IEND", b""))
    return path


class App:
    environment = {}

    def __init__(self, stage):
        self.stage, self.n = stage, 0
        self.pictures = [picture(stage.dir / f"art-{i}.png", i) for i in range(12)]

    def prepare(self):
        pass

    def ask(self, method, **params):
        """A request to the backend, as its command line sends it."""
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(20)
            s.connect(str(self.stage.proxy.path))
            lines = s.makefile()
            lines.readline()
            s.sendall(json.dumps({"id": 1, "method": method, "params": params}).encode() + b"\n")
            for line in lines:
                answer = json.loads(line)
                if answer.get("id") == 1:
                    if answer.get("error"):
                        raise RuntimeError(f"{method}: {answer['error']}")
                    return answer.get("result")

    def reload(self):
        """A document of the config changes."""
        file = self.stage.config / "shell.qml"
        self.program.said()
        file.write_text(self.shell_qml + f"\n// {self.n}\n")
        self.heard("Configuration Loaded")

    def heard(self, text):
        found = []

        def look():
            found.append(self.program.said())
            self.program.check()
            return text in "".join(found)

        wait(text, look, 60)

    def outputs(self):
        """A second screen is plugged in and out. Always the same: configs remember what each name was set to."""
        names = [o["name"] for o in json.loads(self.stage.swaymsg("-r", "-t", "get_outputs"))]
        if len(names) < 2:
            self.stage.swaymsg("create_output")
            time.sleep(0.6)
        self.stage.swaymsg("output", "HEADLESS-2", "disable")
        time.sleep(0.4)
        self.stage.swaymsg("output", "HEADLESS-2", "enable")
        time.sleep(0.6)

    def backend(self):
        """Connections break, and every fourth time the backend itself dies."""
        if self.n % 4:
            self.stage.proxy.drop()
        else:
            self.stage.stop_backend(signal.SIGKILL)
            time.sleep(0.5)
            self.stage.start_backend()
        time.sleep(1.5)

    def windows(self):
        """The window is hidden and shown."""
        self.ask("ui.hide")
        time.sleep(0.5)
        self.ask("ui.show")
        time.sleep(0.8)


class Shell(App):
    socket, backend_arguments, backend_socket = "DMS_SOCKET", ["debug-srv"], "dms-*.sock"
    POPUPS = [("dash", ["overview"], []), ("dash", ["media"], []), ("dash", ["wallpaper"], []),
              ("dash", ["weather"], []), ("control-center", [], "hide"), ("notepad", [], []), ("spotlight", [], []),
              ("launcher", [], []), ("clipboard", [], []), ("powermenu", [], []), ("processlist", [], []),
              ("notifications", [], []), ("settings", [], []), ("color-picker", [], []), ("systemupdater", [], []),
              ("window-rules", [], []), ("keybinds", ["sway"], [])]

    def prepare(self):
        config = self.stage.home / ".config/dms"
        config.mkdir(parents=True)
        version = (self.stage.config / "VERSION").read_text().strip().lstrip("v").split("-")[0]
        for mark in (".firstlaunch", ".changelog-" + ".".join(version.split(".")[:2])):
            (config / mark).touch()
        # Short, so that thousands of them expire in minutes.
        times = {f"notificationTimeout{k}": 400 for k in ("Low", "Normal", "Critical")}
        (config / "settings.json").write_text(json.dumps(times | {"weatherEnabled": False}))

    def call(self, target, function, *words):
        return self.program.ipc("call", target, function, *map(str, words))

    def popups(self):
        """Each popup opens and closes."""
        for target, words, close in self.POPUPS:
            self.call(target, "open", *words)
            time.sleep(0.3)
            self.call(target, close or "close")
            time.sleep(0.15)

    def notifications(self):
        """50 notifications with pictures arrive and expire, and the history is cleared."""
        for i in range(50):
            self.stage.tell("notify", self.pictures[i % 12], [400, -1, 700][i % 3])
            time.sleep(0.03)
        time.sleep(0.8)
        if self.n % 2:
            self.stage.tell("unnotify")
        else:
            self.call("notifications", "clearAll")

    def songs(self):
        """10 songs, each with another picture."""
        for _ in range(10):
            self.stage.tell("song", f"file://{picture(self.stage.dir / f'song-{self.n % 5}.png', self.n)}")
            self.n += 1
            time.sleep(0.12)

    def tray(self):
        """Applications with a tray icon start and end."""
        for count in (3, 6, 1, 4, 0):
            self.stage.tell("tray", count)
            time.sleep(0.15)

    def states(self):
        """Battery, networks and Bluetooth devices change 10 times."""
        for _ in range(10):
            self.stage.tell("step")
            time.sleep(0.05)

    def names(self):
        """The services end and start again."""
        for kind in ("player", "power", "network", "bluetooth"):
            self.stage.tell(kind, "stop")
        time.sleep(0.3)
        for kind in ("player", "power", "network", "bluetooth"):
            self.stage.tell(kind, "start")
        time.sleep(0.5)

    def streams(self):
        """Programs play sound and stop."""
        sound = self.stage.dir / "silence.wav"
        if not sound.exists():
            size = 48000 * 4 * 5
            sound.write_bytes(b"RIFF" + struct.pack("<I", size + 36) + b"WAVEfmt " + struct.pack(
                "<IHHIIHH", 16, 1, 2, 48000, 192000, 4, 16) + b"data" + struct.pack("<I", size) + bytes(size))
        for i in range(3):
            self.stage.spawn(f"play-{i}", ["/usr/bin/pw-play", sound])
        time.sleep(0.5)
        for i in range(3):
            self.stage.end(f"play-{i}")
        time.sleep(0.2)

    def pipewire(self):
        """PipeWire restarts."""
        self.stage.stop_pipewire()
        time.sleep(0.5)
        self.stage.start_pipewire()
        time.sleep(1.5)

    def theme(self):
        """Light and dark."""
        self.call("theme", "light" if self.n % 2 else "dark")
        time.sleep(0.6)

    def wallpaper(self):
        """Another wallpaper."""
        file = picture(self.stage.dir / f"wall-{self.n % 6}.png", self.n % 6, 1024)
        self.call("wallpaper", "set", file)
        time.sleep(1)

    def lock(self):
        """The screen is locked and unlocked."""
        self.call("lock", "lock")
        time.sleep(0.7)
        self.call("lock", "unlock")
        time.sleep(0.7)

    # Rounds of a block in the short form.
    LOOPS = {"popups": 2, "notifications": 10, "songs": 8, "tray": 10, "states": 20, "names": 6, "streams": 8,
             "pipewire": 3, "backend": 4, "outputs": 6, "theme": 8, "wallpaper": 8, "lock": 4, "reload": 5}


class Calendar(App):
    socket, backend_arguments, backend_socket = "DANKCAL_SOCKET", ["daemon"], "dankcal-*.sock"
    environment = {"DCAL_ENABLE_HOTRELOAD": "1"}

    def prepare(self):
        folder = self.stage.home / "cal"
        folder.mkdir()
        lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//soak//EN"]
        for i in range(400):
            day = time.strftime("%Y%m%d", time.localtime(time.time() + (i // 5 - 20) * 86400))
            lines += ["BEGIN:VEVENT", f"UID:soak-{i}", "DTSTAMP:20260101T000000Z", f"DTSTART:{day}T{8 + i % 5 * 2:02}0000",
                      f"DTEND:{day}T{9 + i % 5 * 2:02}0000", f"SUMMARY:Event {i}", "END:VEVENT"]
        (folder / "soak.ics").write_text("\r\n".join([*lines, "END:VCALENDAR", ""]))
        subprocess.run([self.stage.options.backend, "account", "add", "local", folder, "--name", "soak"],
                       env=self.stage.env, check=True, capture_output=True)

    def dialogs(self):
        """The window for a new event opens and closes."""
        self.ask("ui.newEvent")
        time.sleep(0.6)
        self.stage.swaymsg('[title="New"]', "kill")
        time.sleep(0.4)

    LOOPS = {"dialogs": 10, "windows": 8, "backend": 4, "outputs": 5, "reload": 5}


class Files(App):
    socket, backend_arguments, backend_socket = "DFILES_SOCKET", ["daemon"], "dfiles-*.sock"
    environment = {"DFILES_ENABLE_HOTRELOAD": "1", "DFILES_KEEP_RUNNING": "1"}

    def prepare(self):
        for d in range(4):
            folder = self.stage.home / f"folder-{d}"
            folder.mkdir()
            for i in range(300):
                (folder / f"file-{i:04}.txt").write_text(f"{i}\n")
            for i in range(12):
                shutil.copy(self.pictures[i], folder / f"picture-{i}.png")

    def folders(self):
        """Each folder is opened in the same window."""
        for d in range(4):
            self.ask("ui.open", path=str(self.stage.home / f"folder-{d}"))
            time.sleep(0.4)

    def changes(self):
        """Files appear and vanish in the folder on show."""
        folder = self.stage.home / "folder-3"
        for i in range(20):
            (folder / f"new-{i}").touch()
        time.sleep(0.4)
        for i in range(20):
            (folder / f"new-{i}").unlink()
        time.sleep(0.4)

    def views(self):
        """Another window opens, shows the properties of a file, and closes."""
        def windows(node):
            own = [node["id"]] if node.get("app_id") else []
            return own + [i for child in node.get("nodes", []) + node.get("floating_nodes", []) for i in windows(child)]

        tree = lambda: set(windows(json.loads(self.stage.swaymsg("-r", "-t", "get_tree"))))
        before = tree()
        self.ask("ui.open", path=str(self.stage.home / "folder-1"), newWindow=True)
        new = wait("a second window", lambda: tree() - before)
        self.ask("ui.properties", paths=[str(self.stage.home / "folder-0/file-0001.txt")])
        time.sleep(0.5)
        self.stage.swaymsg(f"[con_id={new.pop()}]", "kill")
        time.sleep(0.4)

    LOOPS = {"folders": 6, "changes": 8, "views": 8, "windows": 8, "backend": 4, "outputs": 5, "reload": 5}


APPS = {"shell": Shell, "calendar": Calendar, "files": Files}


def difference(before, after):
    """By kind, the largest first."""
    changes = {k: after.get(k, 0) - before.get(k, 0) for k in before.keys() | after.keys()}
    return sorted(((n, k) for k, n in changes.items() if n > 0), reverse=True)


def places(owners):
    """Who holds the heap, whatever the size of a block, which each key starts with."""
    places = {}
    for owner, n in owners.items():
        place = owner.partition("|")[2]
        places[place] = places.get(place, 0) + n
    return places


def settle(program):
    """Longer than what a config puts off, and until the runtime has tidied up, which it does once nothing moves."""
    time.sleep(4)
    last = program.private_kb()
    for _ in range(10):
        time.sleep(1.5)
        now = program.private_kb()
        if abs(now - last) < 256:
            return
        last = now


def block(app, program, name, rounds, line):
    for _ in range(rounds):
        app.n += 1
        getattr(app, name)()
        program.check()
    settle(program)
    return program.census(line)


def soak(app, program, name, rounds):
    """Three blocks. The first fills the caches: only what the other two add counts."""
    began = time.monotonic()
    counts = [block(app, program, name, rounds, line) for line in ("heap", "count", "heap")]
    growth = {}
    for key in COUNTS + SIZES:
        steps = [counts[i + 1][key] - counts[i][key] for i in (0, 1)]
        growth[key] = {"now": counts[2][key], "round": sum(steps) / rounds / 2, "steps": steps}
    # An allocator has its ups and downs. What a round leaves behind shows in both blocks.
    least = {"js_bytes": (4000, 100_000), "heap_bytes": (8000, 1 << 20), "private_kb": (40, 2048)}
    grows = [k for k in COUNTS if min(growth[k]["steps"]) >= max(1, rounds // 10)]
    grows += [k for k in SIZES if min(growth[k]["steps"]) > max(least[k][0] * rounds, least[k][1])]
    return {"loop": name, "rounds": rounds * 3, "seconds": round(time.monotonic() - began), "growth": growth,
            "grows": grows, "kinds": difference(counts[0]["kinds"], counts[2]["kinds"])[:25],
            "owners": difference(places(counts[0]["owners"]), places(counts[2]["owners"]))[:25],
            "descriptor_kinds": difference(counts[0]["descriptor_kinds"], counts[2]["descriptor_kinds"])[:8]}


def row(result):
    g = result["growth"]
    cells = [f"{g[k]['round']:+.2f}".rstrip("0").rstrip(".").replace("+0", "0" if not g[k]["round"] else "+0")
             for k in COUNTS]
    cells += [f"{g['js_bytes']['round'] / 1024:+.1f}", f"{g['heap_bytes']['round'] / 1024:+.1f}",
              f"{g['private_kb']['round']:+.0f}", f"{g['private_kb']['now'] / 1024:.0f}"]
    return f"| {result['loop']} | {result['rounds']} | " + " | ".join(cells) + f" | {', '.join(result['grows']) or '-'} |"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("app", choices=APPS)
    parser.add_argument("--loops", nargs="+", help="only these")
    parser.add_argument("--times", type=float, default=1, help="so many times the rounds of the short form")
    parser.add_argument("--core", type=int, help="run everything on this CPU")
    parser.add_argument("--keep", action="store_true", help="keep the folder with the logs")
    parser.add_argument("--owners", action="store_true",
                        help="name who holds the heap that grew; that takes memory of its own")
    parser.add_argument("--json", type=Path, help="write all numbers there")
    options = parse(parser)
    if options.core is not None:
        os.sched_setaffinity(0, {options.core})
    os.nice(10)
    options.app = APPS[options.app]
    loops = options.loops or [n for n in options.app.LOOPS if options.backend or n != "backend"]
    if unknown := set(loops) - options.app.LOOPS.keys():
        parser.error(f"no such loop: {', '.join(unknown)}")
    stage, results = Stage(options), []
    try:
        stage.take_config(options.config)
        stage.env |= options.app.environment
        app = options.app(stage)
        app.shell_qml = (stage.config / "shell.qml").read_text()
        app.prepare()
        stage.start_backend()
        if options.owners:
            stage.env["DUX_CENSUS_HEAP"] = "1"
        app.program = program = Program(stage)
        time.sleep(5)
        first = program.census()
        print(f"after the start: {first['private_kb'] / 1024:.0f} MB, {first['objects']} objects, "
              f"{first['bindings']} bindings, {first['descriptors']} descriptors, {first['threads']} threads\n")
        heads = [*COUNTS, "script KB", "heap KB", "private KB", "MB now", "grows"]
        print("What each round leaves behind:\n\n| loop | rounds | " + " | ".join(heads) + " |")
        print("| --- " * (len(heads) + 2) + "|", flush=True)
        for name in loops:
            result = soak(app, program, name, max(1, round(app.LOOPS[name] * options.times)))
            results.append(result)
            print(row(result), flush=True)
            if options.json:
                options.json.write_text(json.dumps({"first": first, "loops": results}, indent=1))
        for r in results:
            if r["grows"]:
                print(f"\n{r['loop']} leaves behind:")
                for n, kind in r["kinds"][:12] + r["descriptor_kinds"]:
                    print(f"  {n:6} {kind}")
                for n, owner in r["owners"][:12] if {"heap_bytes", "private_kb"} & set(r["grows"]) else []:
                    print(f"  {n >> 10:6} KB {owner}")
    finally:
        stage.close()
    return any(r["grows"] for r in results)


if __name__ == "__main__":
    sys.exit(main())
