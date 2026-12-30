"""Compare document lifetimes in isolated copies of the three applications."""
import argparse
import os
from statistics import median
from collections import Counter, defaultdict
from contextlib import contextmanager
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
TARGETS = """control-center notifications clipboard dash battery launcher color-picker
powermenu processlist notepad vpn input_method_name systemupdater keybinds mux
powerprofile spotlight spotlight-bar tmux settings workspace-rename""".split()
APPS = ("shell", "calendar", "extra", "files")


def instrument(folder):
    for i, path in enumerate(sorted(folder.rglob("*.qml"))):
        if path.name[0].islower():
            continue
        src = path.read_text()
        root = re.search(r"^([A-Z]\w*(?:\.\w+)*)\s*\{", src, re.M)
        if not root or root[1] in ("Component", "ListModel", "ListElement"):
            continue
        name = path.relative_to(folder).with_suffix("").as_posix()
        marker = f"""
    property QtObject zzCensus{i}: QtObject {{
        Component.onCompleted: console.log("DOC+ {name}", this)
        Component.onDestruction: console.log("DOC- {name}", this)
    }}
"""
        src = src[:root.end()] + marker + src[root.end():]
        if not re.search(r"^import (QtQuick|QtQml)( |$)(?!.* as )", src, re.M):
            src = src[:root.start()] + "import QtQml\n" + src[root.start():]
        path.write_text(src)


def calendar(folder, extra):
    window = folder / "Modules/CalendarWindow.qml"
    src = window.read_text().rstrip()
    assert src.endswith("}")
    if extra:
        sidebar = folder / "Modules/CalendarSidebar.qml"
        text = sidebar.read_text().rstrip()
        sidebar.write_text(text[:-1] + """
    function censusNew() { newCalendarLoader.active = true; newCalendarLoader.item.show({name:"test"}) }
    function censusClose() { newCalendarLoader.active = false; renameLoader.active = false }
}
""")
        src = src[:-1] + """
    Loader { id: reminderTest; active: false; sourceComponent: CalendarRemindersDialog {} }
"""
        steps = [
            ("shortcuts", "helpOverlay.open()"), ("close", "helpOverlay.close()"),
            ("confirm", 'deleteEventsConfirm.show({title:"test"})'), ("close", "deleteEventsConfirm.close()"),
            ("new", "sidebar.censusNew()"), ("close", "sidebar.censusClose()"),
            ("rename", 'sidebar.openRenameCalendar({id:"1",name:"test"})'), ("close", "sidebar.censusClose()"),
            ("reminders", 'reminderTest.active=true; reminderTest.item.show({id:"1",name:"test"})'),
        ]
    else:
        src = src[:-1]
        steps = [(v, f'window.currentView = "{v}"') for v in ("week", "day", "agenda", "tasks", "month")]
        for name, cmd in [
            ("settings", "openSettings()"), ("account", "openAddAccount()"),
            ("event", "openCreateEvent()"), ("task", "openCreateTask()"),
            ("search", "openSearch()"), ("goTo", "openGoToDate()"),
            ("import", r'openImport("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR","test.ics")'),
        ]:
            steps.append((name, "window." + cmd))
            steps.append(("close", "window.settingsOpen=false" if name == "settings" else name+"Loader.active=false"))
    src += """
    Timer {
        running: true
        interval: 750
        repeat: true
        property int stage: 0
        onTriggered: {
            switch (stage++) {
"""
    for i, (name, cmd) in enumerate(steps + [("end", "Qt.quit()")]):
        src += f'case {i}: console.log("MARK {name}"); {cmd}; break;\n'
    window.write_text(src + "}\n}\n}\n}\n")


def prepare(ref, work, app):
    name = "calendar" if app == "extra" else app
    source = ref / ("dux-" + name) / "quickshell"
    folder = work / app
    shutil.copytree(source, folder, ignore=lambda d, _: ["DCommon"] if Path(d) == source else [])
    common = source / "DCommon"
    if not (common / "Common").is_dir() and name == "files":
        common = ref / "dux-files-recursive/quickshell/DCommon"
    if not (common / "Common").is_dir():
        common = ref / "dux-qml-common/DCommon"
    shutil.copytree(common, folder / "DCommon")
    instrument(folder)
    if name == "calendar":
        calendar(folder, app == "extra")


def command(target, opening):
    if target in ("battery", "vpn", "input_method_name"):
        return ("widget", "toggle", target)
    if opening:
        return (target, "open", *{"dash": ["overview"], "keybinds": ["auto"]}.get(target, []))
    return (target, "hide" if target == "control-center" else "close")


class Cpu:
    """The process clock (CPUCLOCK_SCHED) includes exited threads. Keep the last
    known charge for any Mesa worker that exits between sampling boundaries."""
    def __init__(self, pid):
        self.pid = pid
        self.tasks = Path(f"/proc/{pid}/task")
        self.workers = {}

    def now(self):
        for task in self.tasks.iterdir():
            try:
                if (task / "comm").read_text().startswith(("llvmpipe", "softpipe")):
                    tid = int(task.name)
                    self.workers[tid] = int((task / "schedstat").read_text().split()[0])
            except (FileNotFoundError, ProcessLookupError):
                continue
        total = time.clock_gettime_ns((~self.pid << 3) | 2)
        ui = int((self.tasks / str(self.pid) / "schedstat").read_text().split()[0])
        return ui, total - sum(self.workers.values())


def measure(proc, call, cpu, log, rounds):
    time.sleep(7)
    os.sched_setaffinity(proc.pid, {int(cpu)})
    clock = Cpu(proc.pid)

    def elapsed(first, last):
        return [(b - a) / 1e6 for a, b in zip(first, last)]

    with open(log + ".ms", "w") as output:
        for index in range(int(rounds)):
            for target in TARGETS:
                start = clock.now()
                call(*command(target, True))
                time.sleep(.95 if target == "settings" else .7)
                split = clock.now()
                call(*command(target, False))
                time.sleep(.6)
                print(index, target, *elapsed(start, split), *elapsed(split, clock.now()), file=output, flush=True)


def timings(work, rounds):
    def samples(label):
        rows = defaultdict(dict)
        for line in (work / f"shell-{label}.log.ms").read_text().splitlines():
            i, name, *values = line.split()
            if len(values) != 4:
                raise RuntimeError("rerun both binaries for process CPU data")
            rows[name][int(i)] = tuple(map(float, values))
        for name in TARGETS:
            if set(rows[name]) != set(range(rounds)):
                raise RuntimeError(f"incomplete {label} timing for {name}")
        return {name: tuple(map(median, zip(*(data[i] for i in range(1, rounds)))))
                for name, data in rows.items()}

    qt, rune = samples("qt"), samples("rune")
    print("| Target | Qt open UI | Rune open UI | Qt open CPU | Rune open CPU |"
          " Qt close UI | Rune close UI | Qt close CPU | Rune close CPU |")
    print("|---|" + "---:|" * 8)
    for t in TARGETS:
        cells = [f"{x:.2f}" for pair in zip(qt[t], rune[t]) for x in pair]
        print(f"| {t} | " + " | ".join(cells) + " |")


@contextmanager
def running(binary, config, log, phase, seconds=90, env=None):
    """The program once it has loaded. Each line of the log starts with the phase it came in."""
    ready = threading.Event()
    proc = subprocess.Popen([binary, "--no-color", "-p", config], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            env=env)
    program = SimpleNamespace(proc=proc, phase=phase, loaded=False)

    def drain():
        with proc.stdout, open(log, "wb") as output:
            for line in proc.stdout:
                output.write(program.phase.encode() + b" " + line)
                if b"Configuration Loaded" in line:
                    program.loaded = True
                    ready.set()
        ready.set()

    reader = threading.Thread(target=drain)
    reader.start()
    try:
        if not ready.wait(seconds) or not program.loaded or proc.poll() is not None:
            raise RuntimeError(f"load failed, see {log}")
        yield program
    finally:
        program.phase = "end"
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(8)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        reader.join()


def capture(app, binary, config, log, cpu="", rounds="6"):
    if cpu == "keyboard":
        from keyboard import trial
        return trial(binary, config, log, rounds)
    phase = "startup" if app == "shell" else "window"
    with running(binary, config, log, phase) as program:
        proc = program.proc

        def call(*args):
            subprocess.run([binary, "ipc", "--pid", str(proc.pid), "call", *args], check=True,
                           timeout=25, stdout=sys.stderr)

        if cpu:
            measure(proc, call, cpu, log, rounds)
        elif app == "shell":
            time.sleep(9)
            for target in TARGETS:
                program.phase = target
                call(*command(target, True))
                time.sleep(.95 if target == "settings" else 1.2)
                program.phase = "close"
                call(*command(target, False))
                time.sleep(.85)
        elif app == "files":
            time.sleep(6)
        elif proc.wait(60):
            raise RuntimeError(f"calendar failed, see {log}")


def read(path, app):
    data = defaultdict(lambda: [Counter(), Counter(), Counter()])
    alive = {}
    phase = "window"
    for line in path.read_text(errors="replace").splitlines():
        if app in ("shell", "files"):
            phase = line.split(" ", 1)[0]
        elif mark := re.search(r"MARK (\w+)", line):
            phase = mark[1]
        match = re.search(r"DOC([-+]) ([\w./-]+) .*?\((0x\w+)", line)
        if not match:
            continue
        direction, name, addr = match.groups()
        if direction == "+":
            alive[addr] = phase
        if phase not in ("startup", "close", "end"):
            data[phase][direction == "-"][name] += 1
            if direction == "-" and alive.get(addr) == phase:
                data[phase][2][name] += 1
        if direction == "-":
            alive.pop(addr, None)
    if not data or (app in ("calendar", "extra") and phase != "end"):
        raise RuntimeError(f"incomplete trace in {path}")
    return data


def counts(events, key=None):
    return "/".join(str(c[key] if key else sum(c.values())) for c in events)


def report(work, apps):
    details = []
    print("| Opening | Qt +/−/both | Rune +/−/both | Types differing |\n|---|---:|---:|---:|")
    for app in apps:
        qt, rune = [read(work / f"{app}-{label}.log", app) for label in ("qt", "rune")]
        for phase in TARGETS if app == "shell" else dict.fromkeys([*qt, *rune]):
            if app == "extra" and phase == "window":
                continue
            a, b = qt[phase], rune[phase]
            names = sorted(set().union(*a, *b))
            diff = [k for k in names if any(a[i][k] != b[i][k] for i in (0, 2))]
            print(f"| {app} {phase} | {counts(a)} | {counts(b)} | {len(diff)} |")
            for k in diff:
                details.append(f"| {app} {phase} | {k} | {counts(a,k)} | {counts(b,k)} |")
    print("\n| Opening | Document | Qt +/−/both | Rune +/−/both |\n|---|---|---:|---:|")
    print("\n".join(details))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--ref", type=Path, default=Path.home() / "dux-rune/ref")
    parser.add_argument("--qt", type=Path)
    parser.add_argument("--rune", type=Path)
    parser.add_argument("--app", action="append", choices=APPS)
    parser.add_argument("--cpu", type=int, help="time the uninstrumented shell on this logical CPU")
    parser.add_argument("--rounds", type=int, default=6)
    args = parser.parse_args()
    if args.cpu is not None and (args.app or args.rounds < 2):
        parser.error("--cpu times the shell alone, with at least two rounds")
    work = args.work.resolve()
    if args.cpu is not None:
        work = work / "timings"
    work.mkdir(parents=True, exist_ok=True)
    timed = args.cpu is not None
    apps = ("shell",) if timed else args.app or APPS
    for app in apps:
        config = args.ref.resolve() / "dux-shell/quickshell/shell.qml" if timed else work / app / "shell.qml"
        if not timed and (args.qt or args.rune) and not (work / app).exists():
            prepare(args.ref.resolve(), work, app)
        for label, binary in (("qt", args.qt), ("rune", args.rune)):
            if binary:
                with tempfile.TemporaryDirectory() as runtime:
                    subprocess.run(["dbus-run-session", "--", "bash", HERE / "session.sh", runtime, app,
                                    binary.absolute(), config, work / f"{app}-{label}.log",
                                    str(args.cpu) if timed else "", str(args.rounds)],
                                   check=True)
    if timed:
        timings(work, args.rounds)
    else:
        report(work, apps)


if __name__ == "__main__":
    if sys.argv[1:2] == ["capture"]:
        capture(*sys.argv[2:])
    else:
        main()
