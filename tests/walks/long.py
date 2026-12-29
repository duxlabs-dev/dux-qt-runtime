"""long.py script SIDE OPERATION CYCLES for a fixed guarded run, or long.py APP [MINUTES] [SEED]: half an hour of random use in one process of ours. Counts what it leaves behind, and compares its end with a fresh start of the same home."""
import difflib, json, os, random, re, shutil, socket, sys, time, traceback
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE / "steps")]
from moves import *
from random_screens import PLACES, SCREENS, SECOND, send, sway, tow
from random_steps import AVOID, press_on, pull, rest_on, turn_on
from rig import App, WALK, program, wait
from sandbox import require_guard
from shell_lib import ipc
from shell_use import notify
from specs import SPECS
from walk import ADDRESS, Walker, lines
import cal_random, files_random, random_steps, shell_random

AVOID |= {"Restart", "Shut down", "Log out", "Reboot", "Suspend", "Hibernate", "Lock"}


def translated(words):
    """What the apps write for them in other languages."""
    def go(node):
        if not isinstance(node, dict): return
        for k, v in node.items():
            if k in words: yield from [v] if isinstance(v, str) else v.values() if isinstance(v, dict) else ()
            yield from go(v)
    for path in (WALK / "src").glob("*/**/poexports/*.json"): yield from go(json.loads(path.read_text()))


AVOID |= set(translated(AVOID)) - {""}
FRAME = 1000 / 60
ENV = {"DUX_SLOW_TURNS": str(FRAME), "DUX_CENSUS": "{run}/census", "RUST_BACKTRACE": "1"}
# Who allocated what stays. It takes as much memory again, so the other numbers are wrong then.
OWNERS = "LONG_OWNERS" in os.environ
if OWNERS: ENV["DUX_CENSUS_HEAP"] = "1"
LANGUAGES = ["de", "ja", "es", "zh_CN", "tr", ""]
PAGES = re.findall(r'"id": "(\w+)"', (WALK / "src/shell/Common/SettingsTabs.qml").read_text())
POPUPS = [("spotlight", "open"), ("control-center", "open"), ("dash", "open", "overview"), ("dash", "open", "media"), ("dash", "open", "wallpaper"), ("dash", "open", "weather"),
          ("notepad", "open"), ("clipboard", "open"), ("notifications", "open"), ("processlist", "open"), ("powermenu", "open"), ("launcher", "open")]


def settings_file(app):
    name = "session.json" if app.name == "shell" else "ui-settings.json"
    found = [p for p in app.home.parent.rglob(name) if ".cache" not in p.parts]
    return found[0] if found else app.home.parent / "xdg" / {"files": "config/dfiles", "calendar": "config/dankcal", "shell": "state/dms"}[app.name] / name


def prefer(key, value):
    """As another window of the settings, or a person with an editor, would write it."""
    def go(w):
        path = settings_file(w.a)
        try:
            with w.a.fixture_file(path, "r") as f:
                now = json.load(f)
        except FileNotFoundError:
            now = {}
        with w.a.fixture_file(path, "w", parents=True) as f:
            json.dump(now | {key: value}, f, indent=2)
        w.say("sleep 1200")
    return go


def arrive(name, folder):
    def go(w):
        to = w.a.home / folder
        if to.is_dir():
            with w.a.fixture_file(to / name, "w") as f:
                f.write(name)
    return go


def seldom(app, r):
    """What only happens now and then."""
    lang = r.choice(LANGUAGES)
    if app == "shell":
        return r.choice([("theme", ipc("theme", "toggle")), ("theme", ipc("theme", "toggle")), (f"language {lang}", prefer("locale", lang))])
    mode = r.choice(["light", "dark"])
    return r.choice([(f"theme {mode}", prefer("themeMode", mode)), (f"language {lang}", prefer("language", lang))])


def visit(app, r):
    """Something of the app that random clicks rarely reach."""
    n = r.randrange(1000)
    if app == "files":
        folder = r.choice(["Pictures", "Documents", "Many", "Downloads", "Pictures/Trip"])
        return r.choice([("tab opens and closes", K("ctrl+t", "ctrl+l", "ctrl+w")), (f"go {folder}", seq(K("ctrl+l"), S(200), K("ctrl+a"), lambda w: w.type(f"{w.a.inside['home']}/{folder}"), S(200), K("enter"), S(500))),
                         ("settings", K("ctrl+,")), ("home", K("alt+home")), (f"view {n % 3 + 1}", K(f"ctrl+{n % 3 + 1}")), ("split", K("f3")), ("search", seq(K("ctrl+f"), T("item-1"), S(600))),
                         (f"arrive {n}", arrive(f"new-{n}.txt", r.choice(["", "Documents"])))])
    if app == "calendar":
        return r.choice([*[(f"view {k}", K(k)) for k in "dwma"], ("today", K("t")), ("new event", seq(K("ctrl+n"), S(500), T("Tea"), K("ctrl+enter"), S(700))), ("new event left", seq(K("ctrl+n"), S(600), K("esc"))),
                         ("search", seq(K("ctrl+f"), T("rev"), S(600))), ("settings", K("ctrl+,")), ("go to date", K("g"))])
    kind = r.choice(["page", "page", "popup", "popup", "notify", "quick"])
    if kind == "page":
        page = r.choice(PAGES)
        return f"page {page}", ipc("settings", "openWith", page)
    if kind == "notify":
        return "notify", notify(f"Note {n}", "Some text " * (n % 9))
    popup = r.choice(POPUPS)
    if kind == "quick":
        return f"{popup[0]} open and gone", seq(ipc(*popup), ipc(popup[0], "hide" if popup[0] == "control-center" else "close"))
    return " ".join(popup), ipc(*popup)


def steps(app, seed):
    r, module = random.Random(f"long {seed}"), {"files": files_random, "calendar": cal_random, "shell": shell_random}[app]
    keys = [k for k in module.KEYS if k != "ctrl+w"]
    kinds = {"click": 30, "right": 8, "double": 6, "rest": 6, "wheel": 9, "drag": 8, "type": 6, "key": 16, "esc": 8, "visit": 20, "seldom": 2, "send": 2, "tow": 2, "scale": 2, "plug": 2}
    while True:
        a, b, (x, y) = r.random(), r.random(), r.choice(PLACES)
        kind = r.choices(list(kinds), list(kinds.values()))[0]
        match kind:
            case "click": yield f"click {a:.3f}", press_on(a)
            case "right": yield f"right {a:.3f}", press_on(a, "right")
            case "double": yield f"double {a:.3f}", press_on(a, times=2)
            case "rest": yield f"rest {a:.3f}", seq(rest_on(a), S(900))
            case "wheel": yield f"wheel {a:.3f}", turn_on(a, *[r.choice([1, -1])] * r.randint(1, 4))
            case "drag": yield f"drag {a:.3f} {b:.3f}", pull(a, b, r.random() < 0.8)
            case "type": word = r.choice(module.PARTS.words); yield f"type {word}", T(word)
            case "key": word = r.choice(keys); yield f"key {word}", K(*[word] * r.choice([1, 1, 2, 4]))
            case "esc": yield "esc", K("esc")
            case "visit": yield visit(app, r)
            case "seldom": yield seldom(app, r)
            case "send": yield f"send {x} {y}", send(x, y)
            case "tow": yield f"tow {x} {y}", tow(x, y)
            case "scale": scale = r.choice(["1", "1.25", "1.5", "2"]); yield f"scale {scale}", sway(f"{SECOND}scale {scale}")
            case "plug":
                yield "unplug", sway(SECOND + "disable", 1500)
                yield f"click {b:.3f} on one screen", press_on(b)
                yield "plug in", sway(SECOND + "enable", 1500)


HIT = []


def noted(visible):
    """What the last steps chose from, for telling later what one of them did."""
    def go(w, *how):
        found = visible(w, *how)
        HIT[:] = [*HIT, [(f[4].get("text"), [round(v) for v in f[4]["box"]], f[0]) for f in found]][-3:]
        return found
    return go


random_steps.visible = noted(random_steps.visible)


class Long:
    def __init__(self, name, out):
        self.name, self.out, self.asked, self.at_log = name, out, [], 0
        self.locked = False
        self.app, self.seen, self.slow, self.said = None, Counter(), [], {}

    def begin(self, prepare=None, *, scripted=None):
        spec = dict(SPECS[self.name])
        spec |= {"env": spec.get("env", {}) | ENV} | ({"prepare": prepare, "setup": ""} if prepare else {})
        if scripted:
            if not (WALK / "bin/wearheap.so").is_file():
                raise RuntimeError("run setup.sh to install the heap probe")
            spec["env"]["LONG_ALLOC"] = "{run}/allocated"
        if scripted and self.op in ("selection", "clipboard"):
            spec["env"]["LONG_SELECTION"] = "1"
        if scripted and self.op == "restart":
            spec["env"]["LONG_RESTART"] = "1"
        if scripted and self.op in ("lock", "settings"):
            spec["env"]["LONG_SWAYMSG"] = "1"
            spec["prepare"] = prepare_inputs
        if scripted and self.op == "lock":
            spec["env"]["WAYLAND_DEBUG"] = "client"
            spec["prepare"] = prepare_lock
        if scripted:
            spec.setdefault("compositor", {})["WAYLAND_DEBUG"] = "server"
        self.side = scripted or "ours"
        screens = SCREENS if not scripted or self.op in ("scale", "output") else ()
        self.app = App(self.name, self.side, spec, screens=screens, random=not scripted)
        ask = self.app.ask
        def timed(line):
            start = time.time()
            try: return ask(line)
            finally: self.asked.append((start, time.time()))
        self.app.ask = timed
        self.app.ready()
        self.app.check_folders()
        self.at_log, self.w = 0, Walker(self.app)
        self.pid = wait("the process", lambda: program(self.app))
        self.main = [n["id"] for n in self.app.windows()][:1]
        self.title = next((n["name"] for n in self.app.windows()), None)

    def news(self, step):
        """What the log got since, with the turns that were slow while nobody asked for the state."""
        with open(self.app.run / "program.log", errors="replace") as f:
            f.seek(self.at_log)
            text = f.read()
            self.at_log = f.tell()
        for line in text.splitlines():
            line = re.sub(r"\x1b\[[0-9;]*m", "", line).strip()
            if m := re.match(r"dux-turn at=([\d.]+) ms=([\d.]+) processor=([\d.]+) drawing=([\d.]+)", line):
                at, ms, work, draw = map(float, m.groups())
                if not any(a <= at and at - ms / 1000 <= b for a, b in self.asked[-400:]):
                    self.slow.append((step, ms, work, draw))
            elif line and not line.startswith("ipc "):
                line = same(line)
                self.seen[line] += 1
                self.said.setdefault(line, step)
                self.locked |= "Starting pam session" in line

    def stays(self, step):
        """Whether the main window is still the one it was. One that comes back is another to the compositor."""
        there = {n["id"]: n["name"] for n in self.app.windows()}
        if not self.main or self.main[0] in there: return
        again = [i for i, title in there.items() if title == self.title]
        if again: self.main = again[:1]
        elif not there: self.main = [self.reopen()]
        line = f"THE WINDOW {'IS ANOTHER' if again else 'WAS CLOSED'}, there were {list(there.values())}"
        self.seen[line] += 1
        if self.said.setdefault(line, step) == step: self.said[f"{line} hit"] = [f[int(float(step.split()[1]) * len(f))] if re.search(r"^\w+ 0\.\d", step) and f else len(f) for f in HIT]

    def reopen(self):
        """As the app's entry in a launcher does it: the daemon asks the program for its window."""
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(20)
            s.connect(str(next(self.app.run.glob({"files": "dfiles-*.sock", "calendar": "dankcal-*.sock"}[self.name]))))
            said = s.makefile()
            said.readline()
            ask = {"files": ("ui.open", {"path": self.app.inside["home"]}), "calendar": ("ui.show", {})}[self.name]
            s.sendall(json.dumps({"id": 1, "method": ask[0], "params": ask[1]}).encode() + b"\n")
            wait("the window again", self.app.windows, 10)
        self.w.say("sleep 1000")
        return self.app.windows()[0]["id"]

    def home(self):
        """Back to where it began, as far as a person would go."""
        w = self.w
        w.a.sway_msg(0, SECOND + "enable")
        w.a.sway_msg(0, SECOND + "scale 1.5")
        w.say("sleep 500")
        w.a.measure()
        if self.name == "shell":
            ipc("lock", "unlock")(w)
            for popup in dict.fromkeys(p[0] for p in POPUPS): ipc(popup, "hide" if popup == "control-center" else "close")(w)
            ipc("settings", "close")(w)
            ipc("notifications", "clearAll")(w)
        w.keys("esc", "esc", "esc", "esc", gap=250)
        for _ in range(4):
            # A question that Escape leaves open.
            try: w.click("Cancel")
            except IndexError: break
            w.keys("esc", gap=400)
        for n in w.a.windows():
            if n["id"] not in self.main and self.main: w.a.sway_msg(0, f"[con_id={n['id']}] kill")
        w.say("sleep 500")
        if self.name != "shell":
            if not w.a.windows(): raise RuntimeError("no window left")
            send(300, 200)(w)
            w.keys(*{"files": ["alt+home", "ctrl+1"], "calendar": ["t", "m"]}[self.name], gap=300)
        w.a.move(5, 1190)
        w.say("sleep 6500")
        return w.a.settle(6, 1)

    def census(self):
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(60)
            start = time.time()
            s.connect(str(self.app.run / "census"))
            s.sendall(b"heap\n" if OWNERS else b"count\n")
            c = json.loads(s.makefile().read())
            self.asked.append((start, time.time()))
        return c

    def count(self):
        c = self.census() if self.side == "ours" else {}
        time.sleep(0.3)
        proc = Path(f"/proc/{self.pid}")
        c["private_kb"] = sum(int(n) for n in re.findall(r"^Private_\w+:\s+(\d+)", (proc / "smaps_rollup").read_text(), re.M))
        c["threads"] = len(os.listdir(proc / "task"))
        c["pss_kb"] = int(re.search(r"^Pss:\s+(\d+)", (proc / "smaps_rollup").read_text(), re.M)[1])
        c["watches"] = c["dmabufs"] = 0
        handles, gpu, clients = Counter(), 0, set()
        for fd in (proc / "fd").iterdir():
            try: target, info = os.readlink(fd), (proc / "fdinfo" / fd.name).read_text()
            except OSError: continue
            handles[re.sub(r"\d{2,}", "N", target)] += 1
            c["watches"] += info.count("inotify wd:")
            c["dmabufs"] += int("exp_name:" in info)
            client = re.search(r"drm-client-id:\s*(\d+)", info)
            if client and client[1] not in clients:
                clients.add(client[1])
                gpu += sum(int(n) for n in re.findall(r"drm-(?:memory|total)-(?:vram|gtt|local0|system0?):\s*(\d+) KiB", info))
        c |= {"handles": handles, "descriptors": sum(handles.values()), "gpu_kb": gpu, "surfaces": len(self.app.ask("dump"))}
        return c


def same(line):
    line = ADDRESS.sub("", line)
    return re.sub(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+ ", "", re.sub(r"\b[pq]\b", "", line))


NUMBERS = ["objects", "held", "engines", "bindings", "connections", "timers", "js_bytes", "heap_bytes", "private_kb", "gpu_kb", "threads", "descriptors", "surfaces"]


def main(name, minutes=25.0, seed="1"):
    require_guard(random=True)
    out = WALK / "out" / f"long-{name}-{seed}-{time.strftime('%H%M%S')}"
    out.mkdir(parents=True)
    use, samples, problems, done = Long(name, out), [], Counter(), []
    say = lambda *t: print(*t, flush=True)
    say(out, *NUMBERS)
    def sample(what):
        state = use.home()
        use.app.check_folders()
        use.news("home")
        c = use.count()
        samples.append(c | {"at": what})
        say(f"{what:>8}", *(c[k] for k in NUMBERS))
        return state
    try:
        use.begin()
        state, start, last = sample("start"), time.time(), time.time()
        for step, do in steps(name, seed):
            try: do(use.w)
            except (IndexError, StopIteration, ValueError): problems[step.split()[0]] += 1
            use.w.say("sleep 250")
            use.app.check_folders()
            done.append(step)
            use.news(step)
            use.stays(step)
            if use.locked:
                # Behind the lock nothing else can be used, and it asks the system for the password.
                ipc("lock", "unlock")(use.w)
                use.locked = False
            if use.app.sandbox.poll() is not None: raise RuntimeError(f"ended at {step}")
            if time.time() - last > 60:
                state, last = sample(f"{(time.time() - start) / 60:.1f}"), time.time()
            if time.time() - start > minutes * 60: break
        state = sample("end")
        use.app.shot(out / "end.png")
        kept = out / "home"
        shutil.copytree(use.app.home.parent, kept, symlinks=True)
        use.app.close()
        shutil.copy(use.app.run / "program.log", out / "program.log")
        use.app.dir.rename(use.app.dir.with_name(use.app.dir.name + "-over"))
        logged = dict(use.seen)
        use.begin(lambda home: shutil.copytree(kept, home.parent, symlinks=True, dirs_exist_ok=True))
        fresh = sample("fresh")
        use.app.shot(out / "fresh.png")
        say("\nend against fresh:")
        for l in [l for l in difflib.unified_diff(lines({"windows": fresh}), lines({"windows": state}), "fresh", "end", n=0, lineterm="") if not l.startswith("@@")][:60]: say("  ", l[:200])
        use.seen = Counter(logged)
    except Exception:
        say(traceback.format_exc(), "after", done[-12:])
        if use.app: use.app.shot(out / "broken.png")
        raise
    finally:
        if use.app:
            use.app.close()
            if (use.app.run / "program.log").is_file():
                shutil.copy(use.app.run / "program.log", out / "last.log")
    (out / "long.json").write_text(json.dumps({"samples": samples, "slow": use.slow, "seen": use.seen, "said": use.said, "steps": done, "missed": problems}))
    say(f"\n{len(done)} steps, {sum(problems.values())} hit nothing, {len(use.slow)} turns over a frame, {sum(s[2] > FRAME for s in use.slow)} of them by their own work")
    for s in sorted(use.slow, key=lambda s: -s[2])[:25]: say("  ", s)


# A fixed operation in a fresh process, with no random steps or fallback actions.
PANELS = {p[0] for p in POPUPS} | {"settings"}
OPS = {"calendar": {"month", "editor", "probe", "fixed"}, "files": {"folder", "tab", "window"},
       "shell": PANELS | {"output", "scale", "theme", "notice", "track", "selection", "wallpaper", "tray", "details", "lock", "restart"}}


def slopes(samples):
    # Leave out the first hundred when the run has at least two later checkpoints.
    rows = [s for s in samples if s["at"] >= 100]
    if len(rows) < 2:
        rows = [s for s in samples if s["at"] >= 10]
    if len(rows) < 2:
        return {}
    x = sum(s["at"] for s in rows) / len(rows)
    d = sum((s["at"] - x)**2 for s in rows)
    return {k: round(100 * sum((s["at"] - x) * (s[k] - rows[0][k]) for s in rows) / d, 4)
            for k in rows[0] if k != "at" and all(type(s.get(k)) in (int, float) for s in rows)}


def bus_rules(a, pid):
    # Only the two private buses. Count rules belonging to the application's PID.
    total = 0
    for bus in ("bus", "system-bus"):
        address = "unix:path=" + a.inside["run"] + "/" + bus
        def call(interface, method, *args):
            result = a.client("busctl", "--address=" + address, "--json=short", "call",
                              "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus" + interface, method, *args)
            return json.loads(result)["data"][0]
        rules = call(".Debug.Stats", "GetAllMatchRules")
        for name, items in rules.items():
            if items and call("", "GetConnectionUnixProcessID", "s", name) == pid:
                total += len(items)
    return total


def rule():
    return "auth required pam_exec.so quiet expose_authtok " + str(WALK / "bin/pam-password.sh") + "\n"


def prepare_inputs(home):
    from sandbox import SWAY
    SPECS["shell"]["prepare"](home)
    (home / "bin").mkdir()
    # Without get_inputs the shell waits indefinitely for the two output streams.
    shutil.copy2(SWAY / "bin/swaymsg", home / "bin/swaymsg")


def prepare_lock(home):
    prepare_inputs(home)
    xdg = home.parent / "xdg"
    pam = xdg / "state/dms/pam"
    pam.mkdir(parents=True)
    if (WALK / "src/shell/assets/pam/login").read_text() != rule():
        raise RuntimeError("private PAM rule missing")
    if (WALK / "bin/pam-password.sh").read_bytes() != (HERE.parents[1] / "crates/dux-services/tests/fixtures/pam-password.sh").read_bytes():
        raise RuntimeError("wrong PAM fixture")
    for f in ("dankshell", "other"): (pam / f).write_text(rule())
    (xdg / "config/dms/settings.json").write_text(json.dumps({"lockPamPath": str(pam / "dankshell")}))
    (home / "bin/dms").symlink_to("/bin/false")


def scripted(side, op, repetitions):
    from subprocess import CalledProcessError
    import signal
    def timeout(*_):
        raise TimeoutError("no response during " + op)
    signal.signal(signal.SIGALRM, timeout)
    if repetitions < 1:
        raise ValueError("positive cycle count required")
    if side not in ("ours", "qt"):
        raise ValueError(side)
    if require_guard() and os.environ.get("WALK_PLAIN") is None:
        raise RuntimeError("set WALK_PLAIN=1 for the scripted fixture paths")
    name = next(app for app, ops in OPS.items() if op in ops)
    out = WALK / "out" / f"script-{side}-{op}-{time.time_ns()}"
    out.mkdir(parents=True)
    use = Long(name, out)
    use.op = op
    services = None
    samples, times, reference = [], {}, {}
    print(out, flush=True)
    try:
        use.begin(scripted=side)
        a, w = use.app, use.w
        if op in ("notice", "track", "tray"):
            if "/soak" not in a.inside["run"]:
                raise RuntimeError("private services require a /soak directory")
            import subprocess
            services = subprocess.Popen(a.host(["/usr/bin/python3", WALK / "bin/services.py"]),
                                        env = a.client_env, stdin = subprocess.PIPE, stdout = subprocess.PIPE, text = True)
            def tell(*words):
                print(*words, sep="\t", file=services.stdin, flush=True)
                answer = services.stdout.readline().strip()
                if answer != "ok": raise RuntimeError(answer)
            if services.stdout.readline().strip() != "ok": raise RuntimeError("no fixture services")
            if op == "tray": tell("tray", "1")
        def art(n):
            import zlib, struct
            path = a.home / f"cover-{n}.png"
            chunk = lambda tag, body: struct.pack(">I", len(body)) + tag + body + struct.pack(">I", zlib.crc32(tag + body))
            pixels = b"".join(b"\0" + bytes((n % 256, n//256, y)) * 256 for y in range(256))
            with a.fixture_file(path, "xb") as f:
                f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 256, 256, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))
            return a.inside["home"] + "/" + path.name
        if op == "wallpaper":
            walls = [art(0), art(1)]
        def cpu():
            return int(Path(f"/proc/{use.pid}/schedstat").read_text().split()[0])
        pages = [page for page in PAGES if not page.startswith("separator_")]
        details = "network bluetooth audioOutput audioInput battery doNotDisturb idleInhibitor diskUsage brightnessSlider runningApps screenshot".split()
        from hitch import pictures
        buffers = set()
        mark = 0
        def log_since(offset):
            with a.fixture_file(a.dir / "sway.log", "r") as f:
                f.seek(offset)
                data = f.read()
                return data, f.tell()
        def sample(i):
            nonlocal mark
            time.sleep(1.5)
            a.check_folders()
            c = use.count()
            data, mark = log_since(mark)
            for new, old in re.findall(r"new id wl_buffer[#@](\d+)|wl_buffer[#@](\d+)\.destroy\(", data):
                if new: buffers.add(new)
                else: buffers.discard(old)
            c["buffers"] = len(buffers)
            if not (a.run / "allocated").is_socket():
                raise RuntimeError("missing allocator socket")
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(3)
                sock.connect(str(a.run / "allocated"))
                c["heap_bytes"], c["mapped_bytes"], *live = map(int, sock.makefile().readline().split())
                if live: c["qt_objects"] = live[0]
            try:
                c["matches"] = bus_rules(a, use.pid)
            except CalledProcessError as e:
                print("bus stats unavailable", e.stderr[:120], flush=True)
            samples.append(c | {"at": i})
            print(i, {k: v for k, v in c.items() if isinstance(v, int)}, flush=True)
            (out / "long.json").write_text(json.dumps(dict(samples=samples, times=times, reference=reference, slopes=slopes(samples))))
        def call(*args):
            with a.fixture_file(a.run / "ipc.in", "w") as f:
                f.write(" ".join(args) + "\n")
            with a.fixture_file(a.run / "ipc.out", "r") as f:
                reply = f.read().strip()
            if (not reply and args != ("lock", "lock") and args[0] != "powermenu") or any(x in reply.lower() for x in ("error", "failed", "not found", "unknown", "not_available")):
                raise RuntimeError((args, reply))
            if i == 1: print(args[0], reply[:60], flush=True)
        def panes():
            return [row[0] for row in a.ask("panes")]
        def visible():
            return a.ask("visible")
        def check(predicate):
            wait(op, predicate, 6, .025)
        def press(key):
            w.keys(key, gap=65)
        def month():
            return a.ask("month")
        def tabs():
            return a.ask("tabs")
        if op == "month":
            press("m")
            initial = month()
            if type(initial) != int: raise RuntimeError(initial)
        sample(0)
        base = visible()
        print("base", base, flush=True)
        if name == "files": print("initial", panes(), tabs(), flush=True)
        i = 0
        if op == "wallpaper":
            call("wallpaper", "set", walls[0])
            time.sleep(1)
        def mark_log():
            with a.fixture_file(a.dir / "sway.log", "r") as f:
                return f.seek(0, 2)
        def first_picture(offset, start):
            log = log_since(offset)[0]
            now = time.time() * 1000
            seen, inputs = pictures(log, now)
            # Older libwayland logs use a wrapping 32-bit microsecond clock.
            if not seen:
                pending = set()
                for stamp, kind, key, what, args in re.findall(r"^\[\s*([\d.]+)\] .*?(wl_surface|wl_keyboard|wl_pointer)@(\d+)\.(\w+)\((.*)\)", log, re.M):
                    t = now - (now - float(stamp)) % (2**32 / 1000)
                    if what in ("key", "button"): inputs.append(t)
                    if what == "attach":
                        if args.startswith("wl_buffer"): pending.add(key)
                        else: pending.discard(key)
                    if what == "commit" and key in pending:
                        pending.remove(key)
                        seen.append((t, key))
            sent = next((x for x in inputs if x >= start), start)
            return next((round(t - sent, 2) for t, _ in seen if t >= sent), None)
        def compare():
            # A common opening after service workloads, timed separately from their loop.
            before = visible()
            trials = []
            for _ in range(3):
                offset = mark_log()
                sent = time.time() * 1000
                t = cpu()
                call("launcher", "open")
                check(lambda: visible() != before)
                time.sleep(.45)
                trials.append([first_picture(offset, sent), round((cpu() - t) / 1e6, 2)])
                call("launcher", "close")
                check(lambda: visible() == before)
                time.sleep(.2)
            reference[i] = trials
            print("reference", i, trials, flush=True)
        def perform(i):
            if op == "lock":
                with a.fixture_file(a.run / "program.log", "r") as f: locked_at = f.seek(0, 2)
                def logged():
                    with a.fixture_file(a.run / "program.log", "r") as f:
                        f.seek(locked_at)
                        return f.read()
                call("lock", "lock")
                check(lambda: re.search(r"\.locked\(\).*wl_keyboard[@#].*\.enter\(", logged(), re.S))
                for f in ("dankshell", "other"):
                    with a.fixture_file(a.home.parent / "xdg/state/dms/pam" / f, "r") as r:
                        if r.read() != rule(): raise RuntimeError("PAM fixture changed")
                time.sleep(.8)
                w.type("right")
                press("enter")
                check(lambda: ".unlock_and_destroy()" in logged())
                time.sleep(.7)
            elif op == "restart":
                with a.fixture_file(a.run / "program.log", "r") as f: previous = f.seek(0, 2)
                with a.fixture_file(a.run / "restart.in", "w") as f: f.write("restart\n")
                with a.fixture_file(a.run / "restart.out", "r") as f:
                    if f.read().strip() != "ok": raise RuntimeError("daemon restart")
                def reconnected():
                    with a.fixture_file(a.run / "program.log", "r") as f:
                        f.seek(previous)
                        return "[DMSService] Connected" in f.read()
                wait("daemon reconnection", reconnected, 15, .1)
                time.sleep(.5)
            elif op == "fixed":
                month()
                month()
            elif op == "probe":
                for _ in range(2): a.ask('probes.find(p=>p.where.startsWith("CalendarWindow:")).shell.displayDate.getMonth()')
            elif op == "track":
                tell("song", "file://" + art(i))
                time.sleep(.12)
            elif op == "tray":
                call("tray", "menu", "soak-10")
                check(lambda: a.ask("trayOpen") is True)
            elif op == "details":
                call("control-center", "openWith", details[(9 if i == repetitions and i >= 100 else i - 1) % len(details)])
                check(lambda: visible() != base)
            elif op == "wallpaper": call("wallpaper", "set", walls[1])
            elif op in PANELS:
                if op == "dash": call(op, "open", "overview")
                elif op == "settings": call(op, "openWith", pages[(9 if i == repetitions and i >= 100 else i - 1) % len(pages)])
                else: call(op, "open")
                check(lambda: visible() != base)
            elif op == "folder":
                w.click("Pictures", times=2)
                check(lambda: panes() == ["/home/walk/Pictures"])
                a.check_folders()
            elif op in ("tab", "window"):
                press("ctrl+t" if op == "tab" else "ctrl+n")
                check(lambda: len(panes()) == 2 if op == "window" else tabs() == 2)
            elif op in ("month", "editor"):
                press("pgdown" if op == "month" else "c")
                check(lambda: month() == (initial + 1) % 12 if op == "month" else visible() != base)
            elif op in ("scale", "output"):
                a.sway_msg(0, SECOND + ("disable" if op == "output" else "scale 1"))
                check(lambda: sum(o["active"] for o in a.sway_msg(3)) == 1 if op == "output" else any(o["name"] == "HEADLESS-2" and o["scale"] == 1 for o in a.sway_msg(3)))
            elif op == "theme": call("theme", "toggle")
            elif op == "selection":
                word = f"Entry-{i}"
                with a.fixture_file(a.run / "entry.in", "w") as f: print(word, file=f)
                with a.fixture_file(a.run / "entry.out", "r") as f:
                    if f.readline().strip() != "sent " + word: raise RuntimeError("unread selection")
                time.sleep(.035)
            elif op == "notice": tell("notify", "", "5000")
            else: raise ValueError(op)

        def restore(i):
            if op == "tray":
                time.sleep(.3)
                w.click("Row 1")
                check(lambda: a.ask("trayOpen") is False)
            elif op == "details":
                time.sleep(.45)
                call("control-center", "hide")
                check(lambda: visible() == base)
            elif op == "wallpaper":
                time.sleep(.7)
                call("wallpaper", "set", walls[0])
                time.sleep(.7)
            elif op in PANELS:
                time.sleep(.45)
                if op == "launcher":
                    w.type("maps")
                    time.sleep(.25)
                call(op, "hide" if op == "control-center" else "close")
                check(lambda: visible() == base)
            elif op == "folder":
                press("alt+up")
                check(lambda: panes() == ["/home/walk"])
                a.check_folders()
            elif op in ("tab", "window"):
                if op == "window":
                    check(lambda: len(a.windows()) == 2)
                    extra = next(n["id"] for n in a.windows() if n["id"] not in use.main)
                    a.sway_msg(0, f"[con_id={extra}] kill")
                else: press("ctrl+w")
                check(lambda: panes() == ["/home/walk"] and tabs() == 1)
            elif op in ("month", "editor"):
                press("pgup" if op == "month" else "esc")
                check(lambda: month() == initial if op == "month" else visible() == base)
            elif op in ("scale", "output"):
                time.sleep(1.2 if op == "scale" else .3)
                a.sway_msg(0, SECOND + ("enable" if op == "output" else "scale 1.5"))
                check(lambda: any(o["name"] == "HEADLESS-2" and o["active"] and o["scale"] == 1.5 for o in a.sway_msg(3)))
                time.sleep(1.2 if op == "scale" else .3)
            elif op == "theme":
                time.sleep(.5)
                call("theme", "toggle")
                time.sleep(.5)
            elif op == "notice":
                time.sleep(.04)
                tell("unnotify")
                if i % 100 == 0 or i in (10, repetitions): call("notifications", "clearAll")

        for i in range(1, repetitions + 1):
            signal.alarm(90)
            timed = i in (1, 10, repetitions) or (name != "shell" and
                    (6 <= i <= 10 or i > repetitions - 5))
            if timed:
                offset = mark_log()
                sent = time.time() * 1000
            t0 = cpu()
            start = time.monotonic()
            perform(i)
            if timed:
                a.ask("1")
                elapsed = (cpu() - t0) / 1e6
                print("cpu", i, elapsed, flush=True)
                times[i] = [round((time.monotonic() - start) * 1000, 2), round(elapsed, 3)]
                time.sleep(.25)
                times[i].append(first_picture(offset, sent))
                print("opened", i, times[i], visible(), flush=True)
            restore(i)
            if i == 10 or i % 100 == 0 or i == repetitions or (repetitions <= 100 and i % 25 == 0):
                if name == "shell" and repetitions >= 50:
                    time.sleep(1)
                    compare()
                sample(i)
            if a.sandbox.poll() is not None: raise RuntimeError("runtime stopped")
        print("per hundred", slopes(samples))
    finally:
        signal.alarm(0)
        if use.app: use.app.close()
        if services:
            services.stdin.close()
            services.wait(timeout=5)


if __name__ == "__main__":
    if sys.argv[1:2] == ["script"]:
        import argparse
        parser = argparse.ArgumentParser()
        parser.add_argument("side", choices=["ours", "qt"])
        parser.add_argument("operation", choices=sorted(set.union(*OPS.values())))
        parser.add_argument("cycles", type=int)
        args = parser.parse_args(sys.argv[2:])
        scripted(args.side, args.operation, args.cycles)
    else:
        main(sys.argv[1], *(float(m) for m in sys.argv[2:3]), *sys.argv[3:4])
