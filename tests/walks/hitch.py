"""hitch.py APP [RUNS [STEPS [BUILDS]]]: what a person waits for. The same steps on Qt and on ours by turns, or on other builds in $WALK_DIR/bin: from the input to the first new picture, and the longest gap in the second after it."""
import tempfile
from sandbox import guarded, preflight, require_guard
import hashlib, json, os, re, statistics, subprocess, sys, threading, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE / "steps")]
from moves import *
from long import prefer
from rig import App, WALK, program
from shell_lib import ipc
from shell_use import notify
from specs import SPECS
from walk import Walker

REST = 1.4
DAY = 86_400_000
AWAY = (400, 540)
theme = lambda mode: prefer("themeMode", mode)
# What is timed, what comes before it, and what clears up after it.
STEP = lambda name, do, before=None, after=None: (name, do, before, after)
press = lambda button="left": lambda w: w.click(None, button=button)
menu = lambda name, at, **how: STEP(name, press("right"), O(at, **how), K("esc"))
click = lambda name, at, after=None, **how: STEP(name, press(), O(at, **how), after)
page = lambda name: STEP(f"page {name}", ipc("settings", "openWith", name))
popup = lambda *words, close="close": STEP(" ".join(words), ipc(*words), None, ipc(words[0], close))

STEPS = {
    "files": [
        menu("file menu", "beta.txt"), menu("folder menu", AWAY), STEP("properties", press(), seq(C("alpha.txt", button="right"), S(400), O("Properties", nth=-1)), K("esc")),
        STEP("search", K("ctrl+f"), None, K("esc", "esc")), STEP("jump", K("ctrl+shift+k"), None, K("esc")), STEP("grid", K("ctrl+2")), STEP("columns", K("ctrl+3")), STEP("list", K("ctrl+1")),
        STEP("big folder", K("enter"), C("Many", kind="text"), K("alt+left")), STEP("split", K("f3"), None, K("f3")), STEP("new tab", K("ctrl+t"), None, K("ctrl+w")), click("tab overview", (888, 76), K("esc")),
        click("text preview", "delta.log"), click("markdown preview", "gamma.md"), STEP("settings", K("ctrl+,"), None, K("esc")), STEP("theme light", theme("light")), STEP("theme dark", theme("dark")),
    ],
    "calendar": [
        *[STEP(f"view {name}", K(key)) for key, name in zip("wdam", ("week", "day", "agenda", "month"))], STEP("next month", K("pgdown"), None, K("t")), click("event", "Planning 14", K("esc")), menu("event menu", "Dentist 0"),
        STEP("new event", K("ctrl+n"), None, K("esc")), STEP("go to date", K("g"), None, K("esc")), STEP("search", K("ctrl+f"), None, K("esc", "esc")), STEP("sidebar", K("s"), None, K("s")),
        STEP("settings", K("ctrl+,")), click("page appearance", "Appearance", K("esc", "esc")), STEP("theme light", theme("light")), STEP("theme dark", theme("dark")),
    ],
    "shell": [
        popup("spotlight", "open"), popup("launcher", "open"), popup("control-center", "open", close="hide"), *[popup("dash", "open", tab) for tab in ("overview", "media", "wallpaper", "weather")],
        *[popup(name, "open") for name in ("notepad", "clipboard", "processlist", "powermenu", "notifications")], STEP("notice", notify("Note", "Some text")), click("bell", (1827, 23), K("esc")),
        STEP("theme", ipc("theme", "toggle")), STEP("theme back", ipc("theme", "toggle")),
        *map(page, ("theme", "dankbar_widgets", "launcher", "keybinds", "display_config", "network", "plugins", "about", "sounds")), STEP("theme in settings", ipc("theme", "toggle"), None, ipc("theme", "toggle")),
        STEP("settings close", ipc("settings", "close")),
    ],
}


class Worked(threading.Thread):
    """What all threads of the program had of the processors, every few milliseconds."""
    def __init__(self, app):
        super().__init__(daemon=True)
        self.pid, self.seen, self.states, self.over = program(app), [], [], False

    def run(self):
        while not self.over:
            total = 0
            for task in Path(f"/proc/{self.pid}/task").glob("*/schedstat"):
                try: total += int(task.read_text().split()[0])
                except (OSError, IndexError): pass
            self.seen.append((time.time() * 1000, total / 1e6))
            main = Path(f"/proc/{self.pid}/stat").read_text().rsplit(")", 1)[1].split()
            self.states.append((self.seen[-1][0], main[0], int(main[9])))
            time.sleep(0.008)

    def between(self, a, b):
        within = [ms for at, ms in self.seen if a - 9 <= at <= b + 9]
        return max(within) - min(within) if within else 0


    def told(self, a, b):
        """The states of the main thread, D for one that waits in the kernel, and how often it waited for the disk."""
        within = [(state, faults) for at, state, faults in self.states if a <= at <= b]
        return "".join(state for state, _ in within), within[-1][1] - within[0][1] if within else 0


LINE = re.compile(r"^\[(\d+):(\d+):([\d.]+)\] (?:\{[^}]*\} )?( -> )?(?:discarded )?(\w+)#(\d+)\.(\w+)\((.*)\)")


def pictures(log, now):
    """When which surface got a new buffer, and when input was handed to the program, by the compositor's log and clock."""
    waiting, cursors, found, inputs = set(), set(), [], []
    for line in log.splitlines():
        m = LINE.match(line)
        if not m: continue
        hours, minutes, seconds, sent, kind, number, what, given = m.groups()
        at = now - (now - ((int(hours) * 60 + int(minutes)) * 60 + float(seconds)) * 1000) % DAY
        if sent and (kind, what) in (("wl_pointer", "button"), ("wl_keyboard", "key")): inputs.append(at)
        elif what == "set_cursor": cursors |= set(re.findall(r"wl_surface#(\d+)", given))
        elif kind == "wl_surface" and what == "attach": (waiting.discard if given.startswith("nil") else waiting.add)(number)
        elif kind == "wl_surface" and what == "commit" and number in waiting:
            waiting.discard(number)
            found.append((at, number))
    return [(at, s) for at, s in found if s not in cursors], inputs


def once(name, runtime, only):
    spec = SPECS[name] | {"compositor": {"WAYLAND_DEBUG": "server"}, "env": SPECS[name].get("env", {}) | {"DUX_SLOW_TURNS": "8"}}
    app, marks = App(name, runtime, spec), []
    try:
        app.ready()
        w, worked = Walker(app), Worked(app)
        worked.start()
        w.say("sleep 1500")
        for turn in ("first", "again"):
            for step, do, before, after in (s for s in STEPS[name] if re.search(only, s[0])):
                try:
                    if before: before(w)
                    w.say("sleep 500")
                    # The words that send the input sleep after it, so the time is taken here.
                    at = time.time() * 1000
                    do(w)
                    time.sleep(max(0, at / 1000 + REST - time.time()))
                    marks.append((turn, step, at))
                    if after: after(w)
                    w.say("sleep 300")
                except (IndexError, StopIteration, ValueError) as e: print("  missed", runtime, turn, step, repr(e), flush=True)
        now = time.time() * 1000
        seen, inputs = pictures((app.dir / "sway.log").read_text(errors="replace"), now)
        turns = [tuple(float(n) for n in m) for m in re.findall(r"dux-turn at=([\d.]+) ms=([\d.]+) processor=([\d.]+) drawing=([\d.]+)", (app.run / "program.log").read_text(errors="replace"))]
        worked.over = True
        return [measured(turn, step, next((t for t in inputs if at < t < at + 100), at), seen, worked, turns) for turn, step, at in marks]
    finally:
        app.close()
        app.dir.rename(app.dir.with_name(f"{app.dir.name}-{time.strftime('%H%M%S')}-over"))


def measured(turn, step, at, seen, worked, turns):
    after = [t for t, _ in seen if at < t < at + REST * 1000]
    r = {"step": f"{step} ({turn})", "first": None, "gap": 0, "idle": 0, "pictures": len(after), "turns": [], "worked": round(worked.between(at, at + REST * 1000))}
    if not after: return r
    r["first"] = after[0] - at
    r["first_worked"], r["first_told"] = worked.between(at, after[0]), worked.told(at, after[0])
    for a, b in zip(after, after[1:]):
        if a > after[0] + 1000: break
        busy = worked.between(a, b)
        kind = "gap" if b - a < 40 or busy > 0.5 * (b - a) else "idle"
        if b - a > r[kind]: r[kind], r[kind + "_at"], r[kind + "_worked"], r[kind + "_told"] = b - a, a - at, busy, worked.told(a, b)
    # A turn is told at its end.
    r["turns"] = [(round(end * 1000 - ms - at), ms, processor, drawing) for end, ms, processor, drawing in turns if at < end * 1000 < at + REST * 1000 + ms and ms > 16]
    return r


def memory():
    used = [int(p.read_text()) >> 20 for p in Path("/sys/class/drm").glob("card*/device/mem_info_vram_*")]
    return sorted(used)


def build(app, name):
    """The commit a build says it is of, and its checksum. The commit alone doesn't tell a build of a changed tree."""
    path = WALK / "bin" / name
    with tempfile.TemporaryDirectory(dir=WALK / "runs") as tmp:
        full = require_guard()
        preflight(Path(tmp), app, name, full)
        cmd = guarded(Path(tmp), app, name, [path, "--version"], tmp, full=full)
        env = {"HOME": tmp, "TMPDIR": tmp, "XDG_RUNTIME_DIR": tmp, "LD_LIBRARY_PATH": str(WALK / f"lib-{name}")}
        said = subprocess.run(cmd, env=env, capture_output=True, text=True, check=True).stdout
    commit = re.search(r"revision (\w+)", said)
    return {"commit": commit[1] if commit else said.strip(), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}


def main(name, runs=5, only="", of="qt,ours"):
    names = of.split(",")
    builds = {n: build(name, n) for n in names}
    for n, b in builds.items(): print(n, b["commit"], b["sha256"], flush=True)
    if len({b["sha256"] for b in builds.values()}) < len(names): sys.exit("two of these are the same build")
    out = WALK / "out" / f"hitch-{name}-{time.strftime('%H%M%S')}.json"
    results = {"builds": builds} | {n: [] for n in names}
    for i in range(int(runs)):
        for runtime in names[:: 1 if i % 2 else -1]:
            if build(name, runtime) != builds[runtime]: sys.exit(f"{runtime} was replaced by another build")
            load = os.getloadavg()[0]
            print(runtime, i, "graphics memory", memory(), "load", load, flush=True)
            results[runtime].append(once(name, runtime, only))
            results.setdefault("load", []).append((runtime, load, os.getloadavg()[0]))
            out.write_text(json.dumps(results))
    table(results)
    print(out)


def table(results):
    mid = lambda rows, key: statistics.median([r[key] for r in rows if r.get(key) is not None] or [-1])
    one, two = names = list(results.get("builds", ("qt", "ours")))
    by = {n: {} for n in names}
    for n in names:
        for run in results[n]:
            for r in run: by[n].setdefault(r["step"], []).append(r)
    rows = [(s, *(mid(by[n].get(s, []), key) for key in ("first", "gap", "idle", "worked") for n in names)) for s in by[two]]
    print(f"{'step':34}" + "".join(f" {f'{key} {one}':>12} {two:>7}" for key in ("first", "gap", "idle", "work")))
    for s, *n in sorted(rows, key=lambda r: -max(r[2] - r[1], r[4] - r[3])): print(f"{s:34}" + "".join(f" {a:12.0f} {b:7.0f}" for a, b in zip(n[::2], n[1::2])))


if __name__ == "__main__":
    if sys.argv[1] == "table": table(json.loads(Path(sys.argv[2]).read_text()))
    else: main(*sys.argv[1:])
