# SPDX-License-Identifier: LGPL-3.0-only
"""Landlock for every launch, plus namespaces unless WALK_NO_NAMESPACES=1."""
import os
import shutil
import subprocess
import sys
import threading
from pathlib import Path

HERE = Path(__file__).resolve().parent
WALK = Path(os.environ.get("WALK_DIR", "/tmp/dux-walk"))
SWAY = Path(os.environ.get("SWAY_PREFIX", "/tmp/qr/wl/usr"))
ARCH = os.uname().machine
QT_TOOLCHAIN = {"aarch64": "gcc_arm64", "x86_64": "gcc_64"}.get(ARCH, f"gcc_{ARCH}")
SWAY_LIBS = os.environ.get("SWAY_LIBS", f"{SWAY}/lib/{ARCH}-linux-gnu:{SWAY}/lib")
GUARD = WALK / "bin/walkguard"
BWRAP = Path("/usr/bin/bwrap")


def namespaces_wanted():
    return os.environ.get("WALK_NO_NAMESPACES") != "1"


def require_guard(random=False):
    full = namespaces_wanted()
    for tool in (GUARD, BWRAP) if full else (GUARD,):
        if not tool.is_file() or not os.access(tool, os.X_OK):
            raise RuntimeError(f"walk refused, missing executable {tool}")
    if random and not full:
        raise RuntimeError("random and long walks refused, WALK_NO_NAMESPACES=1 leaves Landlock alone")
    return full


_reported = threading.Event()
_report_lock = threading.Lock()


def preflight(directory, name, runtime, full):
    cmd = guarded(directory, name, runtime, [], directory, full=full, compositor=True)
    check = subprocess.run(cmd, capture_output=True, env={"PATH": "/usr/bin:/bin"}, text=True, timeout=10)
    if check.returncode or not check.stdout.startswith("Landlock ABI "):
        raise RuntimeError(f"walk refused, sandbox unavailable: {check.stderr.strip()}")
    with _report_lock:
        if not _reported.is_set():
            layer = "bubblewrap isolates host sockets and networking" if full else "no namespaces, host pathname sockets reachable"
            print(f"{check.stdout.strip()}, {layer}.", file=sys.stderr, flush=True)
            _reported.set()


def dependency(path):
    # A configured prefix must never bring back host service sockets or the
    # parent of the runs, even through a symlink.
    resolved = path.resolve()
    blocked = [Path(p) for p in ("/run", "/var/run", "/proc", "/sys", "/dev", "/var/lib/docker", "/var/lib/containers")]
    if (not path.is_absolute() or ".." in path.parts or resolved in (Path("/"), Path.home())
            or WALK.resolve().is_relative_to(resolved) or resolved == (WALK / "runs").resolve()
            or any(resolved.is_relative_to(p) or p.is_relative_to(resolved) for p in blocked)):
        raise ValueError(f"invalid walk dependency {path}")


def guarded(directory, name, runtime, program, cwd, *, full, mapped=False, compositor=False, wire=False, watch=False):
    """Landlock covers file operations. Mount and network namespaces hide host sockets."""
    require_guard()
    if mapped and not full:
        raise ValueError("mapped paths require namespaces")
    if name not in ("files", "calendar", "shell") or not runtime or runtime in (".", "..") or "/" in runtime:
        raise ValueError("unknown walk or runtime")
    root = Path("/fixture") if mapped else directory
    walk, rig = (Path("/tmp/walk"), Path("/tmp/rig")) if mapped else (WALK, HERE)
    args = [BWRAP, "--unshare-all", "--die-with-parent", "--new-session", "--cap-drop", "ALL",
            "--dev", "/dev", "--proc", "/proc", "--dir", "/run", "--dir", "/tmp"]
    reads = []

    def mount(path, dest=None):
        path = Path(path)
        dependency(path)
        args.extend(["--ro-bind", path, dest or path])
        reads.append(dest or path)

    for path in ("/usr/bin", "/usr/lib", "/usr/lib64", "/usr/libexec", "/usr/share", "/etc/fonts",
                 "/etc/ld.so.cache", "/etc/localtime", "/etc/machine-id", "/etc/nsswitch.conf",
                 "/etc/passwd", "/etc/group", "/var/cache/fontconfig"):
        if Path(path).exists():
            args.extend(["--ro-bind", path, path])
    for alias in ("/bin", "/lib", "/lib64"):
        if Path(alias).is_symlink():
            args.extend(["--symlink", os.readlink(alias), alias])
        elif Path(alias).exists():
            args.extend(["--ro-bind", alias, alias])
    if Path("/usr/share/applications").is_dir():
        args.extend(["--tmpfs", "/usr/share/applications", "--remount-ro", "/usr/share/applications"])
    mount(HERE, rig)
    mount(WALK / "bin", walk / "bin")
    if compositor or wire:
        for path in dict.fromkeys([SWAY, *(Path(p) for p in SWAY_LIBS.split(":") if p)]):
            if path.exists() and not path.is_relative_to("/usr") and (path == SWAY or not path.is_relative_to(SWAY)):
                mount(path)
    if compositor and program and program[0] in ("wl-copy", "wl-paste", "notify-send", "grim"):
        tool = shutil.which(program[0])
        if not tool:
            raise RuntimeError(f"missing helper {program[0]}")
        dependency(Path(tool))
        if full:
            args.extend(["--ro-bind", tool, "/tools/" + program[0]])
            reads.append("/tools")
            program = ["/tools/" + program[0], *program[1:]]
        else:
            reads.append(tool)
            program = [tool, *program[1:]]
    if not compositor:
        for sub in dict.fromkeys(["lib-qt", f"lib-{runtime}", f"src/{name}", "shelldata"]):
            mount(WALK / sub, walk / sub)
        dux = Path(os.environ.get("DUX_ROOT", Path.home() / "dux-rune"))
        qt = Path(os.environ.get("WALK_QT_PREFIX", dux / "ref/plugins-oracle/qt6/6.12.1" / QT_TOOLCHAIN))
        if qt.is_dir() and not qt.is_relative_to("/usr"):
            mount(qt)
    if wire:
        # Keep the counter, client and buses in one PID namespace for attribution.
        args.append("--as-pid-1")
        reads.append(Path("/proc"))
        mount(WALK / "src/dux-qml-common")
        mount(HERE.parents[1] / "crates/dux-services/tests/fixtures")
    dependency(directory)
    args.extend(["--bind", directory, root])
    if mapped:
        args.extend(["--symlink", root / "home", "/home", "--symlink", root / "run", "/run/walk"])
    mode = "--check" if not program else "--watch" if watch and not full else "--"
    prefix = [*args, "--chdir", cwd, "--remount-ro", "/", "--"] if full else []
    return list(map(str, [*prefix, walk / "bin/walkguard", root, *reads, mode, *program]))


if __name__ == "__main__":
    # The wire counter and its clients share the selected isolation level.
    directory, app, side, *args = sys.argv[1:]
    base = Path(directory)
    if not args or not args[0].isalnum() or base != WALK / "runs" / f"{app}-{side}-{args[0]}":
        raise ValueError("invalid wire fixture")
    full = require_guard()
    preflight(base, app, side, full)
    cmd = guarded(base, app, side, [base / "wire", app, side, *args], HERE, full=full, wire=True)
    passed = ("WALK_DIR", "SWAY_PREFIX", "SWAY_LIBS", "REPEAT", "TRACE", "SHOTS", "WALK_SECONDS", "WALK_NO_LYRICS", "WAKE_TRACE")
    env = {k: os.environ[k] for k in passed if k in os.environ}
    os.execve(cmd[0], cmd, env | {"HOME": str(base), "PATH": "/usr/bin:/bin", "TMPDIR": str(base)})
