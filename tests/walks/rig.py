"""One app on one runtime, with a home, buses and a headless sway of its own."""
import json, os, re, socket, struct, subprocess, time, zlib
from pathlib import Path

from sandbox import HERE, WALK, SWAY, SWAY_LIBS, guarded, preflight, require_guard

PLAIN = "WALK_PLAIN" in os.environ
DRIVERS = Path("/usr/share/vulkan/icd.d")
LAVAPIPE = next((p for p in (DRIVERS / f"lvp_icd.{os.uname().machine}.json", DRIVERS / "lvp_icd.json") if p.exists()), None)
SOFTWARE = {"LIBGL_ALWAYS_SOFTWARE": "1", "VK_DRIVER_FILES": str(LAVAPIPE), "LP_NUM_THREADS": "3"}
MODS = {"shift": (42, 1), "ctrl": (29, 4), "alt": (56, 8), "super": (125, 64)}
KEYS = {"esc": 1, "backspace": 14, "tab": 15, "enter": 28, "space": 57, "home": 102, "up": 103, "pgup": 104, "left": 105,
        "right": 106, "end": 107, "down": 108, "pgdown": 109, "insert": 110, "delete": 111, "menu": 127, "kpenter": 96,
        "-": 12, "=": 13, "[": 26, "]": 27, ";": 39, "'": 40, "`": 41, "\\": 43, ",": 51, ".": 52, "/": 53, " ": 57}
KEYS |= {c: i + 2 for i, c in enumerate("1234567890")}
for start, row in ((16, "qwertyuiop"), (30, "asdfghjkl"), (44, "zxcvbnm")):
    KEYS |= {c: start + i for i, c in enumerate(row)}
KEYS |= {f"f{i}": 58 + i for i in range(1, 11)} | {"f11": 87, "f12": 88}
SHIFTED = dict(zip('~!@#$%^&*()_+{}|:"<>?', "`1234567890-=[]\\;',./"))
BUTTONS = {"left": 272, "right": 273, "middle": 274, "back": 275, "forward": 276}


def wait(what, check, seconds=20, step=0.02):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        found = check()
        if found:
            return found
        time.sleep(step)
    raise TimeoutError(what)


def program(app):
    mark = f"XDG_RUNTIME_DIR={app.inside['run']}".encode()
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            proc = Path("/proc") / pid
            if (proc / "exe").readlink().name != app.runtime or not below(int(pid), app.sandbox.pid):
                continue
            if b"ipc" in (proc / "cmdline").read_bytes().split(b"\0"):
                continue
            if mark in (proc / "environ").read_bytes().split(b"\0"):
                return int(pid)
        except OSError:
            continue


def below(pid, top):
    while pid > 1:
        if pid == top: return True
        pid = int(Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[1])
    return False


class App:
    def __init__(self, name, runtime, spec, touch=False, screens=(), *, random=False):
        self.full = require_guard(random)
        self.copies = []
        self.sandbox = self.driver = self.sway = self.fingers = None
        try:
            self.open(name, runtime, spec, touch, screens)
        except BaseException:
            self.close()
            raise

    def host(self, program):
        return guarded(self.dir, self.name, self.runtime, program, self.dir, full=self.full, compositor=True)

    def open(self, name, runtime, spec, touch, screens):
        self.name, self.runtime = name, runtime
        # Apps show the path, and p is as wide as q.
        self.dir = WALK / "runs" / f"{os.getpid()}{'q' if runtime == 'qt' else 'p'}"
        self.run, self.home = self.dir / "run", self.dir / "home/walk"
        self.dir.mkdir(parents=True, mode=0o700)
        self.run.mkdir(mode=0o700)
        preflight(self.dir, name, runtime, self.full)
        self.home.mkdir(parents=True)
        for d in ("config", "cache", "data", "state"):
            (self.home.parent / "xdg" / d).mkdir(parents=True)
        spec["prepare"](self.home)
        self.seen_log = 0
        self.mask, self.at = 0, (0, 0)
        env = {"PATH": "/usr/bin:/bin", "HOME": str(self.dir), "XDG_RUNTIME_DIR": str(self.run), "WLR_BACKENDS": "headless",
               "WLR_LIBINPUT_NO_DEVICES": "1", "LD_LIBRARY_PATH": SWAY_LIBS, "TMPDIR": str(self.run),
               "DBUS_SESSION_BUS_ADDRESS": f"unix:path={self.run}/bus", "DBUS_SYSTEM_BUS_ADDRESS": f"unix:path={self.run}/system-bus"}
        env |= SOFTWARE | {"WLR_RENDERER": "pixman", "WALK_FIXTURE_LIB": str(WALK / "bin/libwalkfixture.so")}
        env |= spec.get("compositor", {})
        self.fingers = self.screen(env) if touch else None
        self.sway = subprocess.Popen(self.host([SWAY / "bin/sway", "--unsupported-gpu", "-c", HERE / "host.conf"]), env=env, cwd="/", stdin=subprocess.DEVNULL,
                                     stdout=open(self.dir / "sway.log", "w"), stderr=subprocess.STDOUT)
        self.display = wait("sway", lambda: next((p for p in self.run.glob("wayland-*") if re.search(r"-\d+$", p.name)), None))
        self.ipc = wait("sway's ipc", lambda: next(self.run.glob("sway-ipc.*"), None))
        for i, more in enumerate(screens, 2):
            self.sway_msg(0, "create_output")
            self.sway_msg(0, f"output HEADLESS-{i} {more}")
        self.measure()
        self.driver = subprocess.Popen(self.host([WALK / "bin/walkdrive"]), env=env | {"WAYLAND_DISPLAY": str(self.display), "WALK_DIR": str(WALK)},
                                       stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.client_env = env | {"WAYLAND_DISPLAY": str(self.display)}
        self.start(spec)
        self.link = None

    def screen(self, env):
        """A touch screen, which is another compositor with a window of sway in it."""
        socket = self.run / "touch"
        fingers = subprocess.Popen(self.host([WALK / "bin/walktouch", socket]), env=env | {"WALK_DIR": str(WALK)}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.fingers = fingers
        wait("the touch screen", socket.exists)
        env |= {"WLR_BACKENDS": "headless,wayland", "WAYLAND_DISPLAY": str(socket)}
        return fingers

    def start(self, spec):
        """WALK_PLAIN preserves path names inside the same sandbox."""
        mapped = self.full and not PLAIN
        at = {"walk": WALK, "rig": HERE, "run": self.run, "home": self.home, "xdg": self.home.parent / "xdg"} if not mapped else {
            "walk": "/tmp/walk", "rig": "/tmp/rig", "run": "/run/walk", "home": "/home/walk", "xdg": "/home/xdg"}
        self.inside = {k: str(v) for k, v in at.items()}
        spec = {k: v.format(**at) for k, v in spec.items() if isinstance(v, str)} | {"env": {k: v.format(**at) for k, v in spec.get("env", {}).items()}}
        env = {"HOME": at["home"], "PATH": f"{at['walk']}/bin/quiet:{at['walk']}/bin:/usr/bin:/bin", "LANG": "C.UTF-8", "USER": "walk", "TZ": "UTC", "XDG_RUNTIME_DIR": at["run"],
               "WAYLAND_DISPLAY": self.display.name, "XDG_SESSION_TYPE": "wayland", "XDG_CURRENT_DESKTOP": "sway", "QT_QPA_PLATFORM": "wayland",
               "QS_ICON_THEME": os.environ.get("WALK_ICONS", "Adwaita"), "PIPEWIRE_RUNTIME_DIR": at["run"], "WALK": at["walk"], "RIG": at["rig"],
               **{f"XDG_{d.upper()}_HOME": f"{at['xdg']}/{d}" for d in ("config", "cache", "data", "state")},
               "LD_LIBRARY_PATH": f"{at['walk']}/lib-{self.runtime}", "WALK_SOCKET": f"{at['run']}/walk.sock"} | SOFTWARE | spec["env"]
        env = {k: str(v) for k, v in env.items()}
        program = [f"{at['rig']}/inside.sh", spec["socket"], spec["daemon"], spec.get("setup", ""), f"{at['walk']}/bin/{self.runtime}", "-p", spec["config"]]
        env["TMPDIR"] = str(at["run"])
        program = guarded(self.dir, self.name, self.runtime, program, at["home"], full=self.full, mapped=mapped, watch=True)
        self.sandbox = subprocess.Popen(program, env=env, cwd="/" if self.full else self.home,
                                        stdin=subprocess.DEVNULL if self.full else subprocess.PIPE, stdout=open(self.dir / "program-start.log", "w"), stderr=subprocess.STDOUT)

    def ready(self):
        path = self.run / "walk.sock"
        def connected():
            if self.sandbox.poll() is not None:
                raise RuntimeError(f"{self.runtime} ended: " + (self.dir / "program-start.log").read_text(errors="replace")[-3000:])
            s = socket.socket(socket.AF_UNIX)
            try:
                s.connect(str(path))
                return s
            except OSError:
                return None
        self.link = wait("the probe", connected, 30)
        self.link.settimeout(20)
        self.answers = self.link.makefile()
        # The shell's own surfaces don't take the keyboard by themselves.
        begun = (lambda: self.dump()) if self.name == "shell" else (lambda: any(w["active"] and w["focus"] for w in self.dump()))
        wait("a window to begin with", begun, 20, 0.1)
        self.settle(8, 0.6)

    def query(self, line):
        self.link.sendall(line.replace("\n", " ").encode() + b"\n")
        return self.answers.readline()

    def ask(self, line):
        return json.loads(self.plain(self.query(line)))

    def check_folders(self):
        if self.name != "files":
            return
        # Use the actual path before the display normalisation in plain().
        windows = json.loads(self.query("panes"))
        if not isinstance(windows, list) or not windows:
            raise RuntimeError("no Files window to verify")
        for panes in windows:
            if not isinstance(panes, list) or not panes:
                raise RuntimeError("no Files pane to verify")
            for path in panes:
                try:
                    if not isinstance(path, str):
                        raise ValueError()
                    relative = Path(path).relative_to(self.inside["home"])
                    if ".." in relative.parts:
                        raise ValueError()
                    folder = self.home / relative
                    folder.resolve(strict=True).relative_to(self.home.resolve(strict=True))
                    if not folder.is_dir():
                        raise ValueError()
                except (ValueError, RuntimeError, OSError) as exc:
                    raise RuntimeError(f"unverified Files folder {path!r}") from exc

    def plain(self, text):
        """With the paths the sandbox has, so that both runtimes name the same."""
        return text.replace(self.inside["home"], "/home/walk").replace(self.inside["run"], "/run/walk").replace(self.inside["walk"], "/tmp/walk").replace(self.dir.name, "RUN")

    def dump(self):
        return self.ask("dump")

    def settle(self, seconds=4, quiet=0.25):
        end, last, since = time.monotonic() + seconds, None, time.monotonic()
        while time.monotonic() < end:
            state = self.dump()
            for w in state:
                w["items"] = [i for i in w["items"] if not (i["kind"] == "rect" and 1 <= i["box"][2] <= 2.5 and 14 <= i["box"][3] <= 24)]
            if state != last:
                last, since = state, time.monotonic()
            elif time.monotonic() - since > quiet:
                break
            time.sleep(0.06)
        return last

    def fixture_file(self, path, mode, *, parents=False):
        """Host-side steps must never follow links left by a client."""
        relative = path.relative_to(self.dir)
        if ".." in relative.parts:
            raise ValueError(path)
        flags = os.O_DIRECTORY | os.O_NOFOLLOW
        fd = os.open(self.dir, flags)
        try:
            for part in relative.parts[:-1]:
                if parents:
                    try:
                        os.mkdir(part, dir_fd=fd)
                    except FileExistsError:
                        pass
                child = os.open(part, flags, dir_fd=fd)
                os.close(fd)
                fd = child
            return open(relative.name, mode, opener=lambda name, access: os.open(name, access | os.O_NOFOLLOW, dir_fd=fd))
        finally:
            os.close(fd)

    def log(self):
        path = self.run / "program.log"
        text = path.read_text(errors="replace") if path.exists() else ""
        new, self.seen_log = text[self.seen_log:], len(text)
        return [re.sub(r"\x1b\[[0-9;]*m", "", self.plain(l)) for l in new.splitlines() if l.strip()]

    def files(self):
        """What is on the disk: names, links, what is in small files, and the trash."""
        trash, found = self.home.parent / "xdg/data/Trash", []
        for top, name in ((self.home, ""), (trash / "files", "trash/")):
            for p in top.rglob("*") if top.is_dir() else ():
                path = p.relative_to(top)
                if any(part in (".cache", ".config", ".dbus", "state") for part in path.parts):
                    continue
                if p.is_symlink(): kind = f" -> {self.plain(os.readlink(p))}"
                elif p.is_dir(): kind = "/"
                else: kind = f" {zlib.crc32(p.read_bytes()):08x}" if p.stat().st_size < 65536 else ""
                found.append(f"{name}{path}{kind}")
        return sorted(found)

    def sway_msg(self, kind, body=""):
        s = socket.socket(socket.AF_UNIX)
        s.connect(str(self.ipc))
        s.sendall(b"i3-ipc" + struct.pack("<II", len(body.encode()), kind) + body.encode())
        f = s.makefile("rb")
        size, _ = struct.unpack("<II", f.read(14)[6:])
        return json.loads(f.read(size))

    def windows(self):
        found = []
        def go(node):
            if node.get("app_id") or node.get("window_properties"):
                found.append(node)
            for child in node["nodes"] + node["floating_nodes"]:
                go(child)
        go(self.sway_msg(4))
        return found

    def origin(self, title):
        """Where the window of that title is. Qt adds the application's name to some."""
        for n in self.windows():
            if n["name"] and (n["name"] == title or n["name"].startswith(f"{title} — ")):
                return n["rect"]["x"], n["rect"]["y"]

    def layer(self, w):
        """Where the layer surface or the popup of that size is, else what the window says itself."""
        if "layerOrigin" in w:
            return w["layerOrigin"]
        for output in self.sway_msg(3):
            for l in output.get("layer_shell_surfaces", []):
                e = l["extent"]
                if [e["width"], e["height"]] == w["size"]:
                    return e["x"], e["y"]
        # A popup tells its places in the window it belongs to, which is as large.
        above = [n["rect"] for n in self.windows() if [n["rect"]["width"], n["rect"]["height"]] == w["size"]]
        return (above[-1]["x"], above[-1]["y"]) if above else w["global"]

    def say(self, line, to=None):
        to = to or self.driver
        to.stdin.write(line + "\n")
        to.stdin.flush()
        return to.stdout.readline().strip()

    def touch(self, what, *places):
        """`down` or `move` with a place for each finger."""
        self.say(what + "".join(f" {i} {x / 1920} {y / 1200}" for i, (x, y) in enumerate(places)), self.fingers)

    def lift(self, *fingers):
        self.say("up " + " ".join(map(str, fingers or (0,))), self.fingers)

    def hold(self, *names):
        for m in names:
            self.mask |= MODS[m][1]
            self.say(f"down {MODS[m][0]} {self.mask}")

    def let(self, *names):
        for m in names:
            self.mask &= ~MODS[m][1]
            self.say(f"up {MODS[m][0]} {self.mask}")

    def key(self, chord):
        *mods, key = chord.split("+") if len(chord) > 1 else [chord]
        if key in SHIFTED:
            key, mods = SHIFTED[key], [*mods, "shift"]
        elif len(key) == 1 and key.isupper():
            key, mods = key.lower(), [*mods, "shift"]
        self.hold(*mods)
        self.say(f"down {KEYS[key]} {self.mask}")
        self.say(f"up {KEYS[key]} {self.mask}")
        self.let(*reversed(mods))

    def type(self, text):
        for c in text:
            self.key(c)
            self.say("sleep 12")

    def measure(self):
        """The pointer's places count from corner to corner of all outputs that are on."""
        boxes = [o["rect"] for o in self.sway_msg(3) if o["active"]]
        self.span = (max(b["x"] + b["width"] for b in boxes), max(b["y"] + b["height"] for b in boxes))

    def move(self, x, y, steps=1):
        # The middle of a text is at half a pixel, give or take a trace: both runtimes get the same whole one.
        x, y = int(x + 0.25), int(y + 0.25)
        x0, y0 = self.at
        for i in range(1, steps + 1):
            self.say(f"move {round(x0 + (x - x0) * i / steps)} {round(y0 + (y - y0) * i / steps)} {self.span[0]} {self.span[1]}")
            if steps > 1:
                self.say("sleep 12")
        self.at = (x, y)

    def client(self, *args):
        return subprocess.run(self.host(list(args)), env=self.client_env, stdin=subprocess.DEVNULL,
                              capture_output=True, timeout=10, check=True).stdout

    def copy(self, text, *options):
        # Keep the owner alive in its namespace until the selection is replaced.
        process = subprocess.Popen(self.host(["wl-copy", "--foreground", *options, "--", text]),
                                   env=self.client_env, stdin=subprocess.DEVNULL)
        self.copies.append(process)
        def owned():
            if process.poll() is not None:
                raise RuntimeError("clipboard owner exited")
            try:
                return self.client("wl-paste", "-n", *options) == text.encode()
            except subprocess.CalledProcessError:
                return False
        wait("clipboard owner", owned, 5)

    def shot(self, path):
        grim = SWAY / "bin/grim"
        path.write_bytes(self.client(grim if grim.exists() else "grim", "-"))

    def close(self):
        # The Landlock-only supervisor reaps detached children on pipe EOF.
        if self.sandbox and not self.full:
            self.sandbox.stdin.close()
            self.sandbox.wait()
        for p in (*self.copies, self.sandbox, self.driver, self.sway, self.fingers):
            if p is not None:
                if p.poll() is None:
                    p.kill()
                p.wait()
