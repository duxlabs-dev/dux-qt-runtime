"""Measures the runtime from outside, and Qt's next to it. Needs nothing but Python, and a screen on macOS.

    python tests/perf/run.py [--qt .../dux-qt-runtime] [--ours target/release/dux-qt-runtime] [case ...]
    python tests/perf/run.py --pid PID [--seconds 5]

Cases: `start` (ten starts, median, and the one before them), `idle`, `scroll`, `popup`, `growth` (popups that grow as
they open), `animation`. `window` is from the start of the process to a window on the screen, `picture` to one with something in it (which takes a terminal that may
record the screen), `ticked` to the tick after the first frame. `footprint` is what macOS holds the process to, and on
Linux its private memory.
CPU is of all threads, GPU as the driver counts it for the process. `wakes` are the times a second it took a CPU out of
idle or interrupted one.
"""
import argparse, ctypes, os, re, statistics, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
MAC = sys.platform == "darwin"
CASES = ("start", "idle", "scroll", "popup", "growth", "animation")


class Usage(ctypes.Structure):
    """rusage_info_v4 of <sys/resource.h>."""
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in (
        "user", "system", "idle_wakes", "interrupt_wakes", "pageins", "wired", "resident", "footprint", "start", "exit",
        "child_user", "child_system", "child_idle_wakes", "child_interrupt_wakes", "child_pageins", "child_elapsed",
        "read", "written", "qos_default", "qos_maintenance", "qos_background", "qos_utility", "qos_legacy",
        "qos_initiated", "qos_interactive", "billed_system", "serviced_system", "logical_writes", "max_footprint",
        "instructions", "cycles", "billed_energy", "serviced_energy", "interval_max_footprint", "runnable")]


class Timebase(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


def sample(pid):
    """Seconds of CPU and GPU, wakes and MB so far."""
    if MAC:
        lib, u, base = ctypes.CDLL(None), Usage(), Timebase()
        lib.mach_timebase_info(ctypes.byref(base))
        if lib.proc_pid_rusage(pid, 4, ctypes.byref(u)):
            raise SystemExit(f"{pid} is gone")
        cpu = (u.user + u.system) * base.numer / base.denom / 1e9
        return {"cpu": cpu, "gpu": gpu(pid), "wakes": u.idle_wakes + u.interrupt_wakes, "footprint": u.footprint / 2**20,
                "peak": u.max_footprint / 2**20, "resident": u.resident / 2**20, "instructions": u.instructions}
    stat = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
    memory = dict(re.findall(r"^(\w+):\s+(\d+) kB", open(f"/proc/{pid}/smaps_rollup").read(), re.M))
    switches = 0
    for t in os.listdir(f"/proc/{pid}/task"):
        switches += int(re.search(r"^voluntary_ctxt_switches:\s+(\d+)", open(f"/proc/{pid}/task/{t}/status").read(), re.M)[1])
    return {"cpu": (int(stat[11]) + int(stat[12])) / os.sysconf("SC_CLK_TCK"), "gpu": 0.0, "wakes": switches,
            "footprint": (int(memory["Private_Dirty"]) + int(memory["SwapPss"])) / 1024, "peak": 0.0,
            "resident": int(memory["Rss"]) / 1024, "instructions": 0}


def gpu(pid):
    text = subprocess.run(["ioreg", "-r", "-c", "AGXDeviceUserClient", "-d1", "-l", "-w0"], capture_output=True, text=True).stdout
    total = 0
    for client in text.split("+-o ")[1:]:
        if re.search(rf'"IOUserClientCreator" = "pid {pid},', client):
            total += sum(map(int, re.findall(r'"accumulatedGPUTime"=(\d+)', client)))
    return total / 1e9


class Rect(ctypes.Structure):
    _fields_ = [(n, ctypes.c_double) for n in ("x", "y", "width", "height")]


class Windows:
    """The windows on the screen, and what is in them."""
    def __init__(self):
        self.lib = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
        p, u, n = ctypes.c_void_p, ctypes.c_uint32, ctypes.c_long
        for name, result, *takes in (
            ("CGWindowListCopyWindowInfo", p, u, u), ("CFArrayGetCount", n, p), ("CFArrayGetValueAtIndex", p, p, n),
            ("CFDictionaryGetValue", p, p, p), ("CFNumberGetValue", ctypes.c_bool, p, n, p), ("CFRelease", None, p),
            ("CGWindowListCreateImage", p, Rect, u, u, u), ("CGImageGetDataProvider", p, p),
            ("CGDataProviderCopyData", p, p), ("CFDataGetBytePtr", p, p), ("CFDataGetLength", n, p),
        ):
            f = getattr(self.lib, name)
            f.restype, f.argtypes = result, takes
        self.pid, self.number = (p.in_dll(self.lib, f"kCGWindow{n}") for n in ("OwnerPID", "Number"))
        self.its_bounds = Rect.in_dll(self.lib, "CGRectNull")

    def of(self, pid):
        on_screen, no_window, as_int = 1, 0, 9
        n = ctypes.c_int()
        windows, found = self.lib.CGWindowListCopyWindowInfo(on_screen, no_window), 0
        for i in range(self.lib.CFArrayGetCount(windows)):
            w = self.lib.CFArrayGetValueAtIndex(windows, i)
            self.lib.CFNumberGetValue(self.lib.CFDictionaryGetValue(w, self.pid), as_int, ctypes.byref(n))
            if n.value == pid:
                self.lib.CFNumberGetValue(self.lib.CFDictionaryGetValue(w, self.number), as_int, ctypes.byref(n))
                found = n.value
        self.lib.CFRelease(windows)
        return found

    def filled(self, window):
        """Whether there is more than a colour below the title bar. `None` if we may not look."""
        this_one, no_shadow = 8, 1
        image = self.lib.CGWindowListCreateImage(self.its_bounds, this_one, window, no_shadow)
        if not image:
            return None
        data = self.lib.CGDataProviderCopyData(self.lib.CGImageGetDataProvider(image))
        size = self.lib.CFDataGetLength(data)
        pixels = ctypes.string_at(self.lib.CFDataGetBytePtr(data) + size // 32 * 4, size // 32 * 28)
        self.lib.CFRelease(data)
        self.lib.CFRelease(image)
        # A few come from the corners, and from the window growing as it opens.
        return len(set(memoryview(pixels).cast("I")[::7])) > 100


class Run:
    def __init__(self, program, case):
        self.dir = tempfile.TemporaryDirectory()
        env = os.environ | {"PERF_CASE": case, "QT_MAC_DISABLE_FOREGROUND_APPLICATION_TRANSFORM": "1"}
        env |= {f"XDG_{n}_HOME": f"{self.dir.name}/{n.lower()}" for n in ("STATE", "DATA")}
        env["XDG_RUNTIME_DIR"] = self.dir.name
        self.shown, self.frames, self.log = threading.Event(), (0, 0), []
        self.start = time.monotonic()
        self.p = subprocess.Popen([program, "-p", HERE], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        threading.Thread(target=self.listen, daemon=True).start()

    def listen(self):
        for line in self.p.stdout:
            self.log.append(line)
            if "PERF shown" in line:
                self.took = time.monotonic() - self.start
                self.shown.set()
            elif m := re.search(r"PERF frames (\d+)", line):
                self.frames = int(m[1]), time.monotonic()

    def ready(self):
        if not self.shown.wait(20):
            self.end()
            raise SystemExit("no first frame:\n" + "".join(self.log))
        return self

    def end(self):
        self.p.kill()
        self.p.wait()
        self.dir.cleanup()


def over(pid, seconds, run=None):
    a, (f, since), t = sample(pid), run.frames if run else (0, 0), time.monotonic()
    time.sleep(seconds)
    b, (g, until), t = sample(pid), run.frames if run else (0, 0), time.monotonic() - t
    out = {k: b[k] for k in ("footprint", "peak", "resident")}
    out |= {"cpu %": (b["cpu"] - a["cpu"]) / t * 100, "gpu %": (b["gpu"] - a["gpu"]) / t * 100, "wakes/s": (b["wakes"] - a["wakes"]) / t}
    if g > f:
        fps = (g - f) / (until - since)
        n = fps * t
        out |= {"fps": fps, "cpu ms": (b["cpu"] - a["cpu"]) / n * 1000, "gpu ms": (b["gpu"] - a["gpu"]) / n * 1000,
                "Minstr": (b["instructions"] - a["instructions"]) / n / 1e6}
    return out


def case(program, name, seconds):
    if name == "start":
        runs = []
        windows = Windows() if MAC else None
        for _ in range(11):
            r, took = Run(program, "idle"), {}
            since = lambda: (time.monotonic() - r.start) * 1000
            if MAC:
                while not (w := windows.of(r.p.pid)) and since() < 20000:
                    time.sleep(0.001)
                took["window ms"] = since()
                while (filled := windows.filled(w)) is False and since() < 20000:
                    pass
                if filled:
                    took["picture ms"] = since()
            r.ready()
            runs.append(took | {"ticked ms": r.took * 1000, "cpu ms": sample(r.p.pid)["cpu"] * 1000})
            r.end()
        # The first has cold caches.
        return {k: statistics.median(r[k] for r in runs[1:]) for k in runs[1]} | {"first ms": runs[0]["ticked ms"]}
    r = Run(program, name).ready()
    time.sleep(2)
    out = over(r.p.pid, seconds, r)
    r.end()
    return out


def show(name, who, values):
    print(f"{name:<10}{who:<6}" + "  ".join(f"{k} {v:.4g}" for k, v in values.items()), flush=True)


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--ours", default=os.path.join(HERE, "../../target/release/dux-qt-runtime"))
    a.add_argument("--qt")
    a.add_argument("--pid", type=int)
    a.add_argument("--seconds", type=float, default=4)
    a.add_argument("cases", nargs="*", choices=[*CASES])
    a = a.parse_args()
    if a.pid:
        return show("process", "", over(a.pid, a.seconds))
    for name in a.cases or CASES:
        for who, program in (("ours", a.ours), ("qt", a.qt)):
            if program:
                show(name, who, case(os.path.abspath(program), name, a.seconds))


main()
