"""A desktop of its own for the soak: buses, compositor, PipeWire, made-up services, a backend, and the program itself.

Everything lives below one temporary directory. The environment is made up from nothing, so that no program here finds
the machine's own session, and PATH holds only tools that change nothing outside.
"""
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOLS = ("awk base64 basename bash cat chmod cp cut date dirname echo env false find grep head id ln ls md5sum mkdir mv "
         "ps readlink realpath rm rmdir sed sh sha256sum sleep sort stat tail tee test touch tr true uname uniq wc xargs "
         "swaymsg").split()

SINKS = """context.objects = [
  {{ factory = adapter args = {{
      factory.name = support.null-audio-sink  node.name = soak-{n}  node.description = "Soak {n}"
      media.class = Audio/Sink  object.linger = true  audio.position = [ FL FR ] }} }}
]
"""


def wait(what, check, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        found = check()
        if found:
            return found
        time.sleep(0.02)
    raise TimeoutError(what)


def parse(parser):
    parser.add_argument("config", type=Path, help="the folder with its shell.qml")
    parser.add_argument("--runtime", type=Path, default="target/release/dux-qt-runtime",
                        help="built with --features census to count what is alive")
    parser.add_argument("--backend", type=Path, help="the config's own: dms, dcal or dfiles")
    parser.add_argument("--sway", type=Path, default=shutil.which("sway"))
    parser.add_argument("--gpu", action="store_true", help="draw with the machine's driver, not in software")
    options = parser.parse_args()
    if not options.sway:
        parser.error("no sway: name one with --sway")
    for name in ("runtime", "backend", "config", "sway"):
        if getattr(options, name):
            setattr(options, name, getattr(options, name).expanduser().resolve(strict=True))
    for sent in (signal.SIGTERM, signal.SIGINT):
        signal.signal(sent, lambda *_: sys.exit(130))
    return options


class Proxy:
    """Stands at a fixed path in front of the backend's socket, so that the backend can go and come back."""

    def __init__(self, path):
        self.path, self.target, self.server, self.pairs, self.lock = path, None, None, [], threading.Lock()

    def open(self, target):
        self.target = target
        self.server = socket.socket(socket.AF_UNIX)
        self.path.unlink(missing_ok=True)
        self.server.bind(str(self.path))
        self.server.listen(64)
        threading.Thread(target=self._accept, args=(self.server,), daemon=True).start()

    def _accept(self, server):
        while True:
            try:
                client, _ = server.accept()
            except OSError:
                return
            backend = socket.socket(socket.AF_UNIX)
            try:
                backend.connect(str(self.target))
            except OSError:
                client.close()
                continue
            with self.lock:
                self.pairs = [p for p in self.pairs if p[0].fileno() >= 0] + [(client, backend)]
            for one, other in ((client, backend), (backend, client)):
                threading.Thread(target=self._pump, args=(one, other), daemon=True).start()

    @staticmethod
    def _pump(one, other):
        try:
            while data := one.recv(1 << 16):
                other.sendall(data)
        except OSError:
            pass
        for s in (one, other):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def drop(self):
        """Ends the connections, and goes on taking new ones."""
        with self.lock:
            for pair in self.pairs:
                for s in pair:
                    try:
                        s.shutdown(socket.SHUT_RDWR)
                    except OSError:
                        pass
            self.pairs = []

    def close(self):
        if self.server:
            self.server.shutdown(socket.SHUT_RDWR)
            self.server.close()
            self.server = None
        self.path.unlink(missing_ok=True)
        self.drop()


class Stage:
    def __init__(self, options):
        self.options = options
        # Short, because the path of a socket may have 107 characters.
        self.dir = Path(tempfile.mkdtemp(prefix="soak-", dir=getattr(options, "stage_root", "/tmp")))
        self.processes, self.pipewire, self.backend = {}, [], None
        self.home, self.run, self.bin = (self.dir / n for n in ("home", "run", "bin"))
        for d in (self.home, self.run, self.bin, self.dir / "tmp", self.home / ".config", self.home / ".cache"):
            d.mkdir(mode=0o700)
        for name in TOOLS:
            found = shutil.which(name) or shutil.which(name, path=str(Path(options.sway).parent))
            if found:
                (self.bin / name).symlink_to(found)
        if options.backend:
            (self.bin / Path(options.backend).name).symlink_to(options.backend)
        self.env = {
            "HOME": str(self.home), "XDG_RUNTIME_DIR": str(self.run), "PATH": str(self.bin), "LANG": "C.UTF-8",
            "TMPDIR": str(self.dir / "tmp"), "XDG_SESSION_TYPE": "wayland", "XDG_CURRENT_DESKTOP": "sway",
            "XDG_DATA_DIRS": "/usr/share", "USER": "soak",
            "DBUS_SESSION_BUS_ADDRESS": f"unix:path={self.run}/bus",
            "DBUS_SYSTEM_BUS_ADDRESS": f"unix:path={self.run}/system-bus",
            # Nothing here has business on the network.
            "http_proxy": "http://127.0.0.1:9", "https_proxy": "http://127.0.0.1:9",
        }
        self.proxy = Proxy(self.run / "backend.sock")
        try:
            self.start()
        except BaseException:
            self.close()
            raise

    def take_config(self, source):
        self.config = self.options.config = shutil.copytree(source, self.dir / "config")

    def start(self):
        options = self.options
        if not options.gpu:
            driver = next(Path("/usr/share/vulkan/icd.d").glob("lvp_icd*.json"), None)
            self.env |= {"VK_DRIVER_FILES": str(driver), "LP_NUM_THREADS": "1"}
        bus = (HERE.parent / "walks/bus.conf").read_text()
        for name in ("bus", "system-bus"):
            (self.dir / f"{name}.conf").write_text(bus.replace("RUN/bus", str(self.run / name)))
            self.spawn(name, ["/usr/bin/dbus-daemon", f"--config-file={self.dir / name}.conf", "--nofork"])
            wait(name, (self.run / name).exists)
        self.start_sway()
        self.start_services()
        self.start_pipewire()
        self.env |= dict(e.split("=", 1) for e in getattr(options, "env", None) or [])
        if options.backend:
            self.env[options.app.socket] = str(self.proxy.path)

    def spawn(self, name, command, env=None, **more):
        self.log = self.dir / f"{name}.log"
        with open(self.log, "ab") as log:
            process = subprocess.Popen([str(c) for c in command], env=self.env | (env or {}), cwd=self.dir,
                                       stdin=more.pop("stdin", subprocess.DEVNULL), stdout=more.pop("stdout", log),
                                       stderr=log, start_new_session=True, **more)
        self.processes[name] = process
        return process

    def end(self, name, how=signal.SIGTERM):
        process = self.processes.pop(name, None)
        if process is None:
            return None
        if process.poll() is None:
            process.send_signal(how)
            try:
                process.wait(10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        return process.returncode

    def start_sway(self):
        config = self.dir / "sway.conf"
        config.write_text("xwayland disable\noutput * resolution 1280x800\noutput * bg #203040 solid_color\n")
        sway = Path(self.options.sway).resolve()
        # One unpacked from a package brings its libraries.
        libraries = ":".join(map(str, sway.parent.parent.glob("lib/*-linux-gnu")))
        env = {"WLR_BACKENDS": "headless", "WLR_LIBINPUT_NO_DEVICES": "1",
               # One that takes memory of the GPU has to be asked for.
               "WLR_RENDERER": getattr(self.options, "renderer", "pixman"),
               "SWAYSOCK": str(self.run / "sway.sock")}
        self.sway_env = env | ({"LD_LIBRARY_PATH": libraries} if str(sway.parent) != "/usr/bin" else {})
        before = set(self.run.glob("wayland-*"))
        for old in before:
            old.unlink()
        self.spawn("sway", [sway, "--unsupported-gpu", "-c", config], self.sway_env)
        display = wait("the compositor", lambda: [p for p in self.run.glob("wayland-*") if p.suffix != ".lock"])[0]
        self.env |= {"WAYLAND_DISPLAY": display.name, "SWAYSOCK": env["SWAYSOCK"]}
        wait("sway's socket", (self.run / "sway.sock").exists)

    def swaymsg(self, *words):
        done = subprocess.run([str(self.bin / "swaymsg"), *words], env=self.env | self.sway_env, capture_output=True,
                              text=True, timeout=20)
        if done.returncode:
            raise RuntimeError(f"swaymsg {words}: {done.stdout}{done.stderr}")
        return done.stdout

    def start_services(self):
        self.services = self.spawn("services", ["/usr/bin/python3", HERE / "services.py"], stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, text=True)
        assert self.services.stdout.readline() == "ok\n", self.log.read_text()

    def tell(self, *words):
        self.services.stdin.write("\t".join(map(str, words)) + "\n")
        self.services.stdin.flush()
        answer = self.services.stdout.readline().strip()
        if answer != "ok":
            raise RuntimeError(f"services.py {words}: {answer or 'has ended'}")

    def start_pipewire(self):
        more = self.home / ".config/pipewire/pipewire.conf.d"
        lua = self.home / ".config/wireplumber"
        if not more.exists():
            more.mkdir(parents=True)
            (more / "soak.conf").write_text(SINKS.format(n=1))
            # Not the machine's devices. For WirePlumber 0.4 and for 0.5.
            for folder, names in (("main", ("alsa", "v4l2", "libcamera")), ("bluetooth", ("bluez",))):
                (lua / f"{folder}.lua.d").mkdir(parents=True)
                (lua / f"{folder}.lua.d/99-soak.lua").write_text(
                    "".join(f"if {n}_monitor then {n}_monitor.enabled = false end\n" for n in names))
            (lua / "wireplumber.conf.d").mkdir()
            (lua / "wireplumber.conf.d/soak.conf").write_text(
                "wireplumber.profiles = { main = { hardware.audio = disabled hardware.bluetooth = disabled "
                "hardware.video-capture = disabled } }\n")
        self.spawn("pipewire", ["/usr/bin/pipewire"])
        wait("PipeWire", (self.run / "pipewire-0").exists)
        self.spawn("wireplumber", ["/usr/bin/wireplumber"])

    def stop_pipewire(self):
        for name in ("wireplumber", "pipewire"):
            self.end(name)

    def box(self):
        """A backend looks for the machine's keyboards, radio switch, backlight and Tailscale at paths of their own,
        whatever its environment says. So it gets a /dev, a /run and a network without them, and may write nowhere else.
        """
        if os.environ.get("SOAK_OPEN_BACKEND") == "1":
            return []
        box = ["bwrap", "--die-with-parent", "--unshare-net", "--ro-bind", "/", "/", "--dev", "/dev", "--tmpfs", "/run",
               "--bind", str(self.dir), str(self.dir)]
        box[0] = shutil.which("bwrap") or sys.exit("the backend needs bwrap, to keep it from the machine's devices")
        tried = subprocess.run([*box, "/bin/true"], capture_output=True, text=True)
        if tried.returncode:
            sys.exit(f"the backend can't be kept from the machine's devices: {tried.stderr.strip()}\n"
                     "Leave out --backend, or set SOAK_OPEN_BACKEND=1 on a machine where it may find them.")
        return box

    def start_backend(self):
        if self.options.backend:
            app = self.options.app
            self.spawn("backend", [*self.box(), Path(self.options.backend).resolve(), *app.backend_arguments])
            path = wait("the backend", lambda: next(iter(self.run.glob(app.backend_socket)), None), 30)
            self.proxy.open(path)

    def stop_backend(self, how=signal.SIGTERM):
        self.proxy.close()
        self.end("backend", how)
        for left in self.run.glob(self.options.app.backend_socket):
            left.unlink()

    def close(self):
        if self.options.backend:
            self.stop_backend()
        for name in reversed(list(self.processes)):
            self.end(name)
        if self.options.keep:
            print(f"kept {self.dir}")
        else:
            for folder, _, _ in os.walk(self.dir):
                os.chmod(folder, 0o700)
            shutil.rmtree(self.dir, ignore_errors=True)


class Program:
    """The runtime with its config."""

    def __init__(self, stage):
        self.stage, self.options = stage, stage.options
        self.census_path = self.stage.run / "census"
        self.census_path.unlink(missing_ok=True)
        self.process = self.stage.spawn("program", [self.options.runtime, "-p", self.options.config, "--no-color"],
                                        {"DUX_CENSUS": str(self.census_path), "RUST_BACKTRACE": "1"})
        self.pid, self.log = self.process.pid, self.stage.log
        self.read = self.log.stat().st_size
        wait("the config", lambda: "Configuration Loaded" in self.said(False) or not self.is_alive(), 60)
        self.check()

    def is_alive(self):
        return self.process.poll() is None

    def check(self):
        if not self.is_alive():
            raise RuntimeError(f"the program ended with {self.process.returncode}:\n{self.said()[-3000:]}")

    def said(self, forget=True):
        with open(self.log, errors="replace") as f:
            f.seek(self.read)
            text = f.read()
            if forget:
                self.read = f.tell()
        return text

    def ipc(self, *words):
        done = subprocess.run([self.options.runtime, "ipc", "--pid", str(self.pid), *words], env=self.stage.env,
                              capture_output=True, text=True, timeout=60)
        self.check()
        if done.returncode:
            raise RuntimeError(f"ipc {words}: {done.stdout}{done.stderr}")
        return done.stdout.strip()

    def private_kb(self):
        rollup = Path(f"/proc/{self.pid}/smaps_rollup").read_text()
        return sum(int(n) for n in re.findall(r"^Private_\w+:\s+(\d+)", rollup, re.M))

    def census(self, line="count"):
        """What is alive, and what the system says of the process. Nothing of it needs a debugger."""
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(60)
            s.connect(str(self.census_path))
            s.sendall(line.encode() + b"\n")
            counts = json.loads(s.makefile().read())
        time.sleep(0.2)
        proc = Path(f"/proc/{self.pid}")
        counts["private_kb"] = self.private_kb()
        counts["threads"] = len(os.listdir(proc / "task"))
        counts["descriptors"], counts["watches"], kinds = 0, 0, {}
        for fd in (proc / "fd").iterdir():
            try:
                target = os.readlink(fd)
                info = (proc / "fdinfo" / fd.name).read_text()
            except OSError:
                continue
            counts["descriptors"] += 1
            kind = re.sub(r"\d{2,}", "N", target)
            kinds[kind] = kinds.get(kind, 0) + 1
            counts["watches"] += info.count("inotify wd:")
        counts["descriptor_kinds"] = kinds
        return counts


if __name__ == "__main__":
    sys.exit("run soak.py")
