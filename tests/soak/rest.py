#!/usr/bin/env python3
"""rest.py CONFIG: what a shell does while nobody does anything, before and after each service was started again.

See README.md.
"""
import argparse
import collections
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import dbus

sys.dont_write_bytecode = True
from soak import COUNTS, Shell, difference
from stage import Program, Stage, parse

BUSES = {"session": "bus", "system": "system-bus"}
TICK = os.sysconf("SC_CLK_TCK")


class Threads:
    """How often each thread of a process began to run, and for how long, by the thread's name."""

    def __init__(self, pid):
        self.pid, self.at = pid, time.monotonic()
        self.seen = self.look()

    def look(self):
        seen = {}
        for task in Path(f"/proc/{self.pid}/task").iterdir():
            try:
                name, status = (task / "comm").read_text().strip(), (task / "status").read_text()
                ran = int((task / "schedstat").read_text().split()[0])
            except OSError:
                continue
            # It went to sleep by itself so often, and so it was woken.
            seen[int(task.name)] = (name, int(re.search(r"^voluntary_ctxt_switches:\s+(\d+)", status, re.M)[1]), ran)
        return seen

    def since(self):
        now, seconds, all = self.look(), time.monotonic() - self.at, collections.defaultdict(lambda: [0, 0.0])
        for task, (name, wakes, ran) in now.items():
            _, wakes_before, ran_before = self.seen.get(task, (name, 0, 0))
            all[name][0] += wakes - wakes_before
            all[name][1] += (ran - ran_before) / 1e6
        return {n: {"wakes": round(w / seconds, 2), "ms": round(ms / seconds, 3)} for n, (w, ms) in all.items() if w}


class Bus:
    """What the process has asked a private bus for, and what it sends there."""

    def __init__(self, stage, name, pid):
        self.address, self.pid = f"unix:path={stage.run / BUSES[name]}", pid
        assert "/soak-" in self.address, "not a private bus"
        self.connection = dbus.bus.BusConnection(self.address)
        self.daemon = self.connection.get_object("org.freedesktop.DBus", "/org/freedesktop/DBus", introspect=False)

    def ours(self):
        """The process's connections."""
        def pid(name):
            try:
                return self.daemon.GetConnectionUnixProcessID(name, dbus_interface="org.freedesktop.DBus")
            except dbus.DBusException:
                return None

        names = self.daemon.ListNames(dbus_interface="org.freedesktop.DBus")
        return [str(n) for n in names if n.startswith(":") and pid(n) == self.pid]

    def rules(self):
        """How often each match rule is registered."""
        all = self.daemon.GetAllMatchRules(dbus_interface="org.freedesktop.DBus.Debug.Stats")
        found = collections.Counter()
        for i, name in enumerate(self.ours()):
            # A name that changes with each start of a service would count as a new rule.
            found.update(re.sub(r"(sender|arg0)=':[\d.]+'", r"\1=':N'", str(r)) for r in all.get(name, []))
            found[f"connection {i}"] = 1
        return dict(found)


class Traffic:
    """The messages a process sends on a private bus."""

    def __init__(self, bus):
        self.bus, self.names = bus, bus.ours()
        # Nobody would empty a pipe before the end.
        self.output = tempfile.TemporaryFile("w+")
        self.process = subprocess.Popen(["/usr/bin/dbus-monitor", "--address", bus.address, "--profile"],
                                        stdout=self.output, stderr=subprocess.DEVNULL, text=True)

    def end(self, seconds):
        self.process.terminate()
        self.process.wait()
        self.output.seek(0)
        found = collections.Counter()
        for line in self.output.read().splitlines():
            part = line.split("\t")
            if len(part) >= 8 and part[3] in self.names:
                found[f"{part[0]} {part[6]}.{part[7]}"] += 1
        return {k: round(n / seconds, 3) for k, n in found.items()}


def files(pid):
    """Watches on one file, more than one in the same or in several inotify descriptors."""
    found = collections.Counter()
    for info in Path(f"/proc/{pid}/fdinfo").iterdir():
        try:
            found.update(re.findall(r"inotify wd:\w+ (ino:\w+ sdev:\w+)", info.read_text()))
        except OSError:
            pass
    return sum(n - 1 for n in found.values())


class Rest(Shell):
    def one(self, kind):
        self.stage.tell(kind, "stop")
        time.sleep(1)
        self.stage.tell(kind, "start")

    def player(self):
        self.one("player")
        self.stage.tell("pause")

    def power(self):
        self.one("power")

    def network(self):
        self.one("network")

    def bluetooth(self):
        self.one("bluetooth")

    def tray(self):
        self.stage.tell("tray", 0)
        time.sleep(1)
        self.stage.tell("tray", 3)

    def wireplumber(self):
        self.stage.end("wireplumber")
        time.sleep(0.5)
        self.stage.spawn("wireplumber", ["/usr/bin/wireplumber"])

    def backend(self):
        self.stage.stop_backend()
        time.sleep(1)
        self.stage.start_backend()

    RESTARTS = ["player", "power", "network", "bluetooth", "tray", "wireplumber", "pipewire", "backend"]


def rest(program, buses, seconds):
    """What went on in that time, and what is there at its end."""
    traffic, threads = {n: Traffic(b) for n, b in buses.items()}, Threads(program.pid)
    time.sleep(seconds)
    program.check()
    found = {"threads": threads.since(), "sent": {n: t.end(seconds) for n, t in traffic.items()},
             "rules": {n: b.rules() for n, b in buses.items()}, "same_file": files(program.pid)}
    found["counts"] = program.census("heap")
    found["said"] = program.said()
    return found


def told(what, of):
    t, c = of["threads"], of["counts"]
    rules = {n: sum(v for k, v in r.items() if not k.startswith("connection")) for n, r in of["rules"].items()}
    cells = [f"{sum(v['wakes'] for v in t.values()):.1f}", f"{sum(v['ms'] for v in t.values()):.2f}",
             f"{sum(sum(s.values()) for s in of['sent'].values()):.2f}", rules["session"], rules["system"],
             of["same_file"], *(c[k] for k in COUNTS), f"{c['js_bytes'] / 1024:.0f}", f"{c['heap_bytes'] / 1024:.0f}",
             f"{c['private_kb'] / 1024:.1f}"]
    print(f"| {what} | " + " | ".join(map(str, cells)) + " |", flush=True)


def busiest(of, least=0.05):
    return ", ".join(f"{n} {v['wakes']}/s {v['ms']} ms/s" for n, v in
                     sorted(of["threads"].items(), key=lambda p: -p[1]["wakes"]) if v["wakes"] >= least)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--restarts", nargs="*", default=Rest.RESTARTS, choices=Rest.RESTARTS,
                        help="only these")
    parser.add_argument("--rounds", type=int, default=4, help="how often each service is started again")
    parser.add_argument("--rest", type=int, default=20, help="seconds of rest after each")
    parser.add_argument("--long", type=int, default=240, help="seconds of rest at the start and at the end")
    parser.add_argument("--keep", action="store_true", help="keep the folder with the logs")
    parser.add_argument("--json", type=Path, help="write all numbers there")
    options = parse(parser)
    options.restarts = [r for r in options.restarts if options.backend or r != "backend"]
    options.app = Rest
    stage, all = Stage(options), []

    def note(what, seconds):
        all.append((what, rest(program, buses, seconds)))
        told(*all[-1])

    try:
        stage.take_config(options.config)
        app = Rest(stage)
        app.prepare()
        stage.start_backend()
        app.program = program = Program(stage)
        time.sleep(5)
        stage.tell("tray", 3)
        stage.tell("pause")
        buses = {n: Bus(stage, n, program.pid) for n in BUSES}
        heads = ["after", "wakes/s", "ms CPU/s", "sent/s", "session rules", "system rules", "same file", *COUNTS,
                 "script KB", "heap KB", "private MB"]
        print("| " + " | ".join(heads) + " |\n" + "| --- " * len(heads) + "|", flush=True)
        # What a start puts off is done after it.
        note("the start", 30)
        note("a long rest", options.long)
        # The first round shows what comes once, the others what comes each time.
        for n in range(options.rounds):
            for kind in options.restarts:
                app.n += 1
                getattr(app, kind)()
                time.sleep(4)
                note(f"{kind} {n + 1}", options.rest)
        note("a long rest", options.long)
        note("another", options.long)
    finally:
        if options.json:
            options.json.write_text(json.dumps(all, indent=1))
        stage.close()

    first, last = all[1][1], all[-1][1]
    print(f"\nat rest first: {busiest(first)}\nat rest last:  {busiest(last)}")
    for bus in BUSES:
        print(f"sent on the {bus} bus at rest, a second: {last['sent'][bus] or 'nothing'}")
        print(f"rules more than at first: {difference(first['rules'][bus], last['rules'][bus]) or 'none'}")
    for name in ("kinds", "descriptor_kinds"):
        print(f"{name} more than at first: {difference(first['counts'][name], last['counts'][name])[:15] or 'none'}")
    # Between the first time a service was back and the last, nothing may have come on top.
    for kind in options.restarts if options.rounds else []:
        one, more = (next(of for what, of in way if what.startswith(kind + " ")) for way in (all, reversed(all)))
        grown = {k: more["counts"][k] - one["counts"][k] for k in COUNTS if more["counts"][k] > one["counts"][k]}
        grown |= {f"rules, {bus}": d for bus in BUSES if (d := difference(one["rules"][bus], more["rules"][bus]))}
        grown |= {"same file": more["same_file"]} if more["same_file"] > one["same_file"] else {}
        print(f"{kind}, the last time against the first: {grown or 'the same'}")
    for what, of in all:
        lines = [l for l in of["said"].splitlines() if l.strip()]
        if lines:
            print(f"{what}, {len(lines)} lines in the log: " + " / ".join(lines[:4])[:400])


if __name__ == "__main__":
    main()
