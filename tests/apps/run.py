"""Drive unmodified Quickshell apps in private Sway sessions. See README.md."""

import argparse
import datetime
import json
import os
import re
import shlex
import shutil
import signal
import subprocess as sp
import sys
import tempfile
import time
from pathlib import Path

from cases import load

HERE = Path(__file__).resolve().parent
ROOT = Path(os.environ.get("DUX_ROOT", Path.home() / "dux-rune"))
REF = ROOT / "ref"
SHOW = ROOT / "show/scripts"
TOOLS = Path(os.environ.get("APP_TOOLS", ROOT / "agents/files-run/apps"))
SWAY = Path(os.environ.get("SWAY_PREFIX", "/tmp/qr/wl/usr"))
LIB = TOOLS / "fake/usr/lib/aarch64-linux-gnu"
DAEMONS = REF / "services-oracle/go"
BIN = {
    "qt": Path(
        os.environ.get("APP_QT", REF / "plugins-oracle/build/src/dux-qt-runtime")
    ),
    "rune": TOOLS / "rune",
}
KEYS = {
    c: i + n
    for n, letters in [
        (2, "1234567890-="),
        (16, "qwertyuiop[]"),
        (30, "asdfghjkl;'"),
        (44, "zxcvbnm,./"),
    ]
    for i, c in enumerate(letters)
}
KEYS.update(
    esc=1,
    bs=14,
    tab=15,
    ret=28,
    space=57,
    home=102,
    up=103,
    pgup=104,
    left=105,
    right=106,
    end=107,
    down=108,
    pgdn=109,
    menu=127,
)
KEYS.update({f"f{i}": 58 + i for i in range(1, 11)})
KEYS.update({" ": 57, "del": 111})
MODS = {"shift": (42, 1), "ctrl": (29, 4), "alt": (56, 8), "super": (125, 64)}


def key(chord):
    *mods, k = chord.split("+")
    codes = [MODS[m][0] for m in mods]
    bits = sum(MODS[m][1] for m in mods)
    return (
        [x for c in codes for x in ("down", c)]
        + ["mods", bits, 0, 0, "key", KEYS[k]]
        + [x for c in codes for x in ("up", c)]
        + ["mods", 0, 0, 0, "sleep", 45]
    )


def setup(t, app, name):
    home = t / "Alex"
    home.mkdir()
    cfg = home / ".config/dms"
    cfg.mkdir(parents=True)
    if name == "widgets":
        extras = [
            "runningApps",
            "music",
            "music:activity",
            "privacyIndicator",
            "capsLockIndicator",
            "idleInhibitor",
            "spacer",
            "separator",
            "keyboard_layout_name",
            "input_method_name",
            "vpn",
            "notepadButton",
            "colorPicker",
            "systemUpdate",
            "layout",
            "powerMenuButton",
            "appsDock",
            "island",
        ]
        bar = {
            "id": "default",
            "name": "Sample",
            "enabled": True,
            "position": 0,
            "screenPreferences": ["all"],
            "showOnLastDisplay": True,
            "leftWidgets": extras[:8],
            "centerWidgets": extras[8:12],
            "rightWidgets": extras[12:],
        }
        (cfg / "settings.json").write_text(json.dumps({"barConfigs": [bar]}))
    for m in [".firstlaunch", ".changelog-2.3"]:
        (cfg / m).touch()
    state = home / ".local/state/dms"
    state.mkdir(parents=True)
    (state / "session.json").write_text(
        json.dumps({"wallpaperPath": str(SHOW / "home/wallpaper.png")})
    )
    (home / ".config/niri").mkdir()
    shutil.copy(ROOT / "bench-tools/niri.kdl", home / ".config/niri/config.kdl")
    (t / "run").mkdir(mode=0o700)
    shutil.copytree(SHOW / "home/applications", t / "data/applications")
    for d in ["icons", "mime", "pixmaps"]:
        (t / "data" / d).symlink_to("/usr/share/" + d)
    (t / "passwd").write_text(
        f"alex:x:{os.getuid()}:{os.getgid()}:Alex Doe:{home}:/bin/sh\n"
    )
    (t / "group").write_text(f"alex:x:{os.getgid()}:alex\n")
    if app == "calendar":
        (home / "cal").mkdir()
        lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Aster//EN"]
        for i in range(74):
            start = datetime.datetime(2026, 12, 1, 8) + datetime.timedelta(
                days=i // 2, hours=i % 2 * 6
            )
            lines += [
                "BEGIN:VEVENT",
                f"UID:item-{i}",
                "DTSTAMP:20261201T000000Z",
                f"DTSTART:{start:%Y%m%dT%H%M%S}",
                f"DTEND:{start + datetime.timedelta(hours=1):%Y%m%dT%H%M%S}",
                f"SUMMARY:Event {i}",
                "END:VEVENT",
            ]
        (home / "cal/plan.ics").write_text("\r\n".join(lines + ["END:VCALENDAR", ""]))
    if app == "files":
        shutil.copytree(TOOLS / "fixture", home, dirs_exist_ok=True, symlinks=True)
    if name == "welcome":
        (cfg / ".firstlaunch").unlink()
    if name == "greeter":
        # Only the virtual seat's account and two invented candidates exist here.
        (t / "passwd").write_text(
            f"greeter:x:{os.getuid()}:{os.getgid()}:Greeter:/nonexistent:/bin/false\n"
            "alex:x:2400:2400:Alex Doe:/nonexistent/alex:/bin/sh\n"
            "sky:x:2401:2401:Sky Reed:/nonexistent/sky:/bin/sh\n"
        )
        (t / "group").write_text(f"greeter:x:{os.getgid()}:greeter\n")
        (t / "profiles/users").mkdir(parents=True)
        sessions = t / "data/wayland-sessions"
        sessions.mkdir()
        # Greeter also checks the system directories after XDG_DATA_DIRS.
        # Higher priority hidden entries keep host desktops out of the menu.
        for base in (Path("/usr/local/share"), Path("/usr/share")):
            for sub in ("wayland-sessions", "xsessions"):
                for entry in (base / sub).glob("*.desktop"):
                    (sessions / entry.name).write_text("[Desktop Entry]\nHidden=true\n")
        for session in ("Forest", "Lake"):
            (sessions / (session + ".desktop")).write_text(
                f"[Desktop Entry]\nName={session}\nExec=/bin/false\nType=Application\n"
            )
        app = "greeter"
    src = REF / f"dux-{app}/quickshell"
    shutil.copytree(
        src, t / "config", ignore=lambda d, n: ["DCommon"] if Path(d) == src else []
    )
    common = src / "DCommon"
    if not (common / "Common").is_dir():
        common = REF / (
            "dux-files-recursive/quickshell/DCommon"
            if app == "files"
            else "dux-qml-common/DCommon"
        )
    shutil.copytree(common, t / "config/DCommon")
    if name in ("unfold", "prompts", "samples", "extras"):
        shutil.copy(HERE / "fixtures" / (name + ".qml"), t / "config/probe.qml")
    if name == "welcome":
        (t / "bin").mkdir()
        doctor = t / "bin/dms"
        doctor.write_text("""#!/bin/sh
[ "$1" = doctor ] || exit 1
echo '{"summary":{"ok":1},"results":[{"name":"Sample display","status":"ok","message":"Ready"}]}'
""")
        doctor.chmod(0o755)
    return home


def qt_host(pid):
    # dfiles run can spawn the process which loads the embedded runtime.
    proc = Path("/proc") / str(pid)
    try:
        libs = (proc / "maps").read_text()
        if "/libQt6Core.so.6.12.1" in libs and "/libdux-qt-runtime.so" in libs:
            return pid
        for f in (proc / "task").glob("*/children"):
            try:
                children = f.read_text().split()
            except FileNotFoundError:
                continue
            for child in children:
                found = qt_host(int(child))
                if found:
                    return found
    except (FileNotFoundError, ProcessLookupError):
        pass
    return None


def configure(home, app, variant, group):
    """Change just one preference on the generated home for this run."""
    if variant in ("base", "ar", "de", "zh"):
        return
    cfg = home / ".config"

    def patch(path, **values):
        path.parent.mkdir(parents=True, exist_ok=True)
        before = json.loads(path.read_text()) if path.exists() else {}
        path.write_text(json.dumps(before | values))

    if app == "shell":
        if variant == "light":
            patch(home / ".local/state/dms/session.json", isLightMode=True)
        elif variant == "green":
            patch(cfg / "dms/settings.json", currentThemeName="green")
        else:
            # Same widget set as the fresh default bar. Change only its geometry.
            bar = {
                "id": "default",
                "name": "Main Bar",
                "enabled": True,
                "position": 0,
                "screenPreferences": ["all"],
                "showOnLastDisplay": True,
                "leftWidgets": ["launcherButton", "workspaceSwitcher", "focusedWindow"],
                "centerWidgets": ["music", "clock", "weather"],
                "rightWidgets": [
                    "systemTray",
                    "clipboard",
                    {
                        "id": "sysmon",
                        "enabled": True,
                        "separator": "separate",
                        "metrics": [
                            {"device": "cpu", "vals": ["usage"]},
                            {"device": "memory", "vals": ["used"]},
                        ],
                    },
                    "notificationButton",
                    "battery",
                    "controlCenterButton",
                ],
            }
            bar.update(
                {
                    "bottom": {"position": 1},
                    "left": {"position": 2},
                    "right": {"position": 3},
                    "floating": {"spacing": 20},
                    "large": {"innerPadding": 12},
                }[variant]
            )
            if group == "bar-services":
                bar["leftWidgets"].extend(["vpn", "input_method_name", "systemUpdate"])
            patch(cfg / "dms/settings.json", barConfigs=[bar])
    else:
        target = "dankcal" if app == "calendar" else "dfiles"
        patch(
            cfg / target / "ui-settings.json",
            **{
                "light": {"themeMode": "light"},
                "green": {"presetTheme": "green"},
                "monday": {"firstDayOfWeek": 1},
                "sunday": {"firstDayOfWeek": 0},
                "12h": {"timeFormat": "12h"},
                "24h": {"timeFormat": "24h"},
            }[variant],
        )


def run(a):
    name = a.group
    app = (
        "calendar"
        if name.startswith("cal")
        else "files" if name.startswith(("files", "fall")) else "shell"
    )
    out = a.out.resolve() / name / a.engine
    out.mkdir(parents=True, exist_ok=True)
    cases = [line.split("\t") for line in load(name)]
    cases = [row for row in cases if re.search(a.only, row[0])][a.part :: a.parts]
    with (
        tempfile.TemporaryDirectory(prefix="dux-bench-") as temp,
        (out / f"{a.part}.log").open("wb", buffering=0) as log,
    ):
        t = Path(temp)
        home = setup(t, app, name)
        configure(home, app, a.variant, name)
        rt = t / "run"
        env = {
            "HOME": str(home),
            "USER": "alex",
            "LOGNAME": "alex",
            "LANG": {"ar": "ar_EG.UTF-8", "de": "de_DE.UTF-8", "zh": "zh_CN.UTF-8"}.get(
                a.variant, "C.UTF-8"
            ),
            "TZ": "UTC",
            "XDG_DATA_HOME": str(home / ".local/share"),
            "XDG_DATA_DIRS": str(t / "data"),
            "XDG_CONFIG_HOME": str(home / ".config"),
            "XDG_CACHE_HOME": str(home / ".cache"),
            "XDG_STATE_HOME": str(home / ".local/state"),
            "XDG_RUNTIME_DIR": str(rt),
            "DBUS_SESSION_BUS_ADDRESS": os.environ["DBUS_SESSION_BUS_ADDRESS"],
            "DBUS_SYSTEM_BUS_ADDRESS": os.environ["DBUS_SESSION_BUS_ADDRESS"],
            "PIPEWIRE_RUNTIME_DIR": str(rt),
            "PATH": f"{SWAY}/bin:{TOOLS}/fake/usr/bin:/usr/bin:/bin",
            "LD_LIBRARY_PATH": f"{SWAY}/lib/aarch64-linux-gnu:{LIB}",
            "WLR_BACKENDS": "headless",
            "WLR_RENDERER": "pixman",
            "WLR_HEADLESS_OUTPUTS": "1",
            "WLR_LIBINPUT_NO_DEVICES": "1",
            "WAYLAND_DISPLAY": "wayland-1",
            "LIBGL_ALWAYS_SOFTWARE": "1",
            "VK_DRIVER_FILES": "/usr/share/vulkan/icd.d/lvp_icd.json",
            "LP_NUM_THREADS": "3",
            "QT_QPA_PLATFORM": "wayland",
            "QT_WAYLAND_DISABLE_WINDOWDECORATION": "1",
            "QSG_RHI_BACKEND": "opengl",
            "DMS_DISABLE_HOT_RELOAD": "1",
            "DANKCAL_NO_TRAY": "1",
            "QS_ICON_THEME": "Adwaita",
            "NSS_WRAPPER_PASSWD": str(t / "passwd"),
            "NSS_WRAPPER_GROUP": str(t / "group"),
            "LD_PRELOAD": str(LIB / "libnss_wrapper.so"),
        }
        if name == "welcome":
            env["PATH"] = f"{t}/bin:" + env["PATH"]
        if name == "prompts":
            env["DMS_DISABLE_POLKIT"] = "1"
        if a.variant == "ar" and (TOOLS / "locales").exists():
            env["LOCPATH"] = str(TOOLS / "locales")
        procs = []

        def start(cmd, **kw):
            p = sp.Popen(cmd, env=env | kw, cwd=home, stdout=log, stderr=log)
            procs.append(p)
            return p

        def cmd(args, timeout=9):
            return sp.run(
                args,
                env=env,
                cwd=home,
                stdout=log,
                stderr=log,
                timeout=timeout,
                check=True,
            )

        def mark(txt):
            log.write(f"\n@@ {txt}\n".encode())

        try:
            mode = f"{int(1920 * a.scale)}x{int(1200 * a.scale)}@60Hz scale {a.scale}"
            (t / "sway.conf").write_text(
                f"output HEADLESS-1 mode {mode} bg #242833 solid_color\nxwayland disable\nseat seat0 hide_cursor 100\ndefault_border none\ndefault_floating_border none\n"
                + (
                    'for_window [app_id=".*"] floating enable, move position center\n'
                    if app == "shell"
                    else ""
                )
            )
            if name == "extras":
                start(
                    [
                        "dbus-monitor",
                        "--session",
                        "type='signal',interface='org.freedesktop.Notifications',member='NotificationReplied'",
                    ]
                )
            start(["pipewire"])
            start(["sway", "--unsupported-gpu", "-c", t / "sway.conf"])
            for _ in range(120):
                if (rt / "wayland-1").exists():
                    break
                time.sleep(0.05)
            env["SWAYSOCK"] = str(next(rt.glob("sway-ipc.*.sock")))
            # Sway withdraws keyboard focus when the last temporary injector exits.
            # Retain a keyboard for the lifetime of the desktop, even before the first key.
            start(
                [TOOLS / "in/release/inject", "layout", "us", ",", "sleep", "3600000"]
            )
            env["DFILES_SHELL_DIR"] = str(t / "config")
            tool = (
                DAEMONS / {"files": "dfiles", "calendar": "dcal", "shell": "dms"}[app]
            )
            if name == "files-chooser":
                # Only the embedded host owns the portal bus name.
                shutil.copy(TOOLS.parent / "qt/dfiles", t / "dfiles")
                lib = (
                    BIN["qt"].parent / "libdux-qt-runtime.so.0"
                    if a.engine == "qt"
                    else HERE.parents[1] / "target/release/libdux_qt_runtime.so"
                )
                (t / "libdux-qt-runtime.so.0").symlink_to(lib)
                env["LD_LIBRARY_PATH"] = f"{t}:" + env["LD_LIBRARY_PATH"]
                args = [t / "dfiles", "run"]
            else:
                if name == "greeter":
                    start(
                        [sys.executable, HERE / "greet_fixture.py", rt / "greet.sock"]
                    )
                    for _ in range(100):
                        if (rt / "greet.sock").is_socket():
                            break
                        time.sleep(0.02)
                    else:
                        raise RuntimeError("Missing greeter fixture")
                else:
                    start([tool, "debug-srv" if app == "shell" else "daemon"])
                args = [BIN[a.engine], "--no-color", "-p", t / "config/shell.qml"]
            if name in ("unfold", "prompts", "samples", "extras"):
                args[-1] = t / "config/probe.qml"
            var, pattern = {
                "files": ("DFILES_SOCKET", "dfiles-*.sock"),
                "calendar": ("DANKCAL_SOCKET", "dankcal-*.sock"),
                "shell": ("DMS_SOCKET", "dms-*.sock"),
            }[app]
            if name not in ("files-chooser", "greeter"):
                for _ in range(90):
                    if any(rt.glob(pattern)):
                        break
                    time.sleep(0.05)
                else:
                    raise RuntimeError(f"{tool.name} did not open its socket")
                env[var] = str(next(rt.glob(pattern)))
            if name in ("samples", "welcome"):
                sock = rt / "fixture.sock"
                start([sys.executable, HERE / "service_fixture.py", env[var], sock])
                for _ in range(80):
                    if sock.is_socket():
                        break
                    time.sleep(0.05)
                else:
                    raise RuntimeError("Missing DMS fixture")
                env[var] = str(sock)
            if app == "calendar":
                cmd([tool, "account", "add", "local", home / "cal", "--name", "Aster"])
                # Account creation returns before the daemon finishes importing.
                # Starting either UI mid-import can expose only a prefix of the month.
                for _ in range(100):
                    response = sp.check_output(
                        [
                            tool,
                            "ipc",
                            "events.list",
                            "from=2026-12-01T00:00:00Z",
                            "to=2027-01-10T00:00:00Z",
                        ],
                        env=env,
                        cwd=home,
                        stderr=log,
                        timeout=5,
                    )
                    if len(json.loads(response).get("events") or []) == 74:
                        break
                    time.sleep(0.1)
                else:
                    raise RuntimeError("Calendar fixture did not finish importing")
            if name == "greeter":
                env.update(
                    GREETD_SOCK=str(rt / "greet.sock"),
                    DMS_GREET_CFG_DIR=str(t / "profiles"),
                    DMS_GREETER_BIN="/bin/false",
                    USER="greeter",
                    LOGNAME="greeter",
                )
                args = ["env", "-u", "DBUS_SESSION_BUS_ADDRESS", "-u", "HOME", *args]
            binary = BIN[a.engine]
            client = start(
                args,
                **({"WAYLAND_DEBUG": "client"} if a.protocol else {}),
                LD_PRELOAD=env["LD_PRELOAD"]
                + ":"
                + str(LIB / "faketime/libfaketime.so.1"),
                FAKETIME=(
                    "@2026-12-16 10:30:00"
                    if name == "extras"
                    else "2026-12-16 10:30:00"
                ),
                FAKETIME_DONT_FAKE_MONOTONIC="1",
                NO_FAKE_STAT="1",
                FAKETIME_DONT_RESET="1",
            )

            def inject(*args):
                cmd(
                    [
                        TOOLS / "in/release/inject",
                        *(
                            ["layout", "us", ",", "sleep", "25"]
                            if "key" in args or "mods" in args
                            else []
                        ),
                        *map(str, args),
                    ]
                )

            hold = None
            point = ["960", "600"]

            def act(s):
                nonlocal hold, point
                k, _, v = s.partition(":")
                if k == "wait":
                    time.sleep(int(v) / 1000)
                elif k == "photo":
                    photo = t / "sample.png"
                    shutil.copy(SHOW / "home/wallpaper.png", photo)
                    if v == "draw":
                        options = json.dumps({"image": str(photo), "finish": []})
                        act("do:IPC screenshot drawImage " + shlex.quote(options))
                    else:
                        start(
                            [
                                "notify-send",
                                "-a",
                                "Photo",
                                "-h",
                                "string:image-path:" + photo.as_uri(),
                                "Illustration",
                                "Sunset",
                            ]
                        )
                elif k == "expand":
                    if tag.rsplit("-", 1)[0] in (
                        "launcher",
                        "lock_screen",
                        "security_accounts",
                    ):
                        time.sleep(3.5)
                    for _ in range(4):
                        act("do:IPC inspection expand " + v)
                        time.sleep(0.3)
                elif k == "widget":
                    # Logical centres from a Qt capture of each generated layout.
                    axes = {
                        "bottom": (
                            1177,
                            [22, 935, 1046, 1642, 1690, 1760, 1807, 1840, 1892],
                        ),
                        "left": (22, [22, 566, 635, 897, 940, 985, 1025, 1058, 1101]),
                        "right": (
                            1897,
                            [22, 566, 635, 897, 940, 985, 1025, 1058, 1101],
                        ),
                        "floating": (
                            39,
                            [37, 935, 1046, 1625, 1665, 1740, 1791, 1826, 1877],
                        ),
                        "large": (
                            29,
                            [31, 935, 1046, 1587, 1644, 1720, 1777, 1818, 1876],
                        ),
                    }
                    fixed, along = axes[a.variant]
                    names = [
                        "launcher",
                        "clock",
                        "weather",
                        "clipboard",
                        "cpu",
                        "memory",
                        "notifications",
                        "battery",
                        "control",
                    ]
                    pos = along[names.index(v)]
                    x, y = (
                        (fixed, pos) if a.variant in ("left", "right") else (pos, fixed)
                    )
                    inject(
                        "move",
                        x,
                        y,
                        1920,
                        1200,
                        "sleep",
                        175,
                        "press",
                        272,
                        "sleep",
                        80,
                        "release",
                        272,
                        "sleep",
                        400,
                    )
                elif k == "sway":
                    cmd(["swaymsg", "-s", env["SWAYSOCK"], v])
                elif k == "do":
                    if v.startswith("IPC "):
                        cmd(
                            [
                                binary,
                                "ipc",
                                "--pid",
                                str(client.pid),
                                "call",
                                *shlex.split(v[4:]),
                            ]
                        )
                    elif "dfiles " in v:
                        if v.startswith("mkdir"):
                            (home / "T").mkdir(exist_ok=True)
                            (home / "T/notes.md").write_text("other")
                        cmd(
                            [
                                tool,
                                *[
                                    x.replace("$HOME", str(home))
                                    for x in shlex.split(v.split("dfiles ", 1)[1])
                                ],
                            ]
                        )
                    elif v.startswith("printf "):
                        for x in ("one", "two"):
                            cmd(["wl-copy", x])
                            time.sleep(0.3)
                    elif v.startswith("for i"):
                        for n in range(1, 4):
                            cmd(
                                [
                                    "notify-send",
                                    "-a",
                                    f"App{n}",
                                    f"Title {n}",
                                    f"Body {n}",
                                ]
                            )
                    elif v.startswith("notify-send "):
                        for x in v.split(" & ")[0].split("; "):
                            start(
                                shlex.split(x.replace("$CONFIG", str(t / "config")))
                            )
                        time.sleep(0.25)
                    else:
                        raise ValueError(v)
                elif k == "chooser":
                    method = "SaveFile" if v == "save" else "OpenFile"
                    options = {
                        "directory": "{'directory': <true>}",
                        "multiple": "{'multiple': <true>}",
                        "save": "{'current_name': <'report.txt'>}",
                    }.get(v, "{}")
                    start(
                        [
                            "gdbus",
                            "call",
                            "--session",
                            "--dest",
                            "org.freedesktop.impl.portal.desktop.dfiles",
                            "--object-path",
                            "/org/freedesktop/portal/desktop",
                            "--method",
                            "org.freedesktop.impl.portal.FileChooser." + method,
                            "/org/freedesktop/portal/desktop/request/sample/" + v,
                            "com.example.Demo",
                            "",
                            "Choose",
                            options,
                        ]
                    )
                elif k == "k":
                    inject(*key(v))
                elif k == "key":
                    inject("key", v)
                elif k == "type":
                    inject(
                        *[
                            x
                            for c in v
                            for x in key("shift+" + c.lower() if c.isupper() else c)
                        ]
                    )
                elif k == "scroll":
                    inject(
                        "move",
                        *v.split(","),
                        1920,
                        1200,
                        "sleep",
                        110,
                        # Qt Wayland can discard a compressed wheel event on
                        # pointer leave. Keep the virtual device alive through rest.
                        *(["wheel", 1800, "sleep", 220] * 6),
                        "sleep",
                        1000,
                    )
                elif k == "wheel":
                    inject(
                        "move",
                        *point,
                        1920,
                        1200,
                        "sleep",
                        65,
                        "wheel",
                        int(v) * 120,
                        "sleep",
                        90,
                    )
                elif k == "move":
                    point = v.split(",")
                    inject("move", *v.split(","), 1920, 1200)
                elif k == "drop":
                    if hold:
                        hold.wait(5)
                        hold = None
                elif k in ("drag", "mdrag", "hold", "mclick"):
                    points = v.split(",")
                    pre, post = [], []
                    if k.startswith("m"):
                        code, bits = MODS[points.pop(0)]
                        pre = ["down", code, "mods", bits, 0, 0]
                        post = ["up", code, "mods", 0, 0, 0]
                    x, y, *to = points
                    if k == "hold":
                        hold = start(
                            [
                                TOOLS / "in/release/inject",
                                "move",
                                x,
                                y,
                                "1920",
                                "1200",
                                "sleep",
                                "110",
                                "press",
                                "272",
                                "sleep",
                                "80",
                                "glide",
                                *to,
                                "280",
                                "sleep",
                                "3600",
                                "release",
                                "272",
                            ]
                        )
                        time.sleep(0.55)
                        return
                    inject(
                        "move",
                        x,
                        y,
                        1920,
                        1200,
                        "sleep",
                        110,
                        *pre,
                        "press",
                        272,
                        "sleep",
                        80,
                        *(["glide", *to, 280, "sleep", 180] if to else []),
                        "release",
                        272,
                        *post,
                    )
                else:
                    x, y, *b = s.split(",")
                    inject(
                        "move",
                        x,
                        y,
                        1920,
                        1200,
                        "sleep",
                        125,
                        "click",
                        273 if b else 272,
                    )

            def settle():
                # Keep transient OSD captures inside their lifetime.
                if name in ("osd", "samples"):
                    return
                prev = None
                stable = 0
                for _ in range(24 if a.retry else 12):
                    thumb = sp.check_output(
                        ["grim", "-s", "0.125", "-t", "ppm", "-"],
                        env=env,
                        timeout=3,
                        stderr=log,
                    )
                    if (
                        prev
                        and len(prev) == len(thumb)
                        and sum(abs(x - y) > 6 for x, y in zip(prev, thumb)) < 90
                    ):
                        stable += 1
                        if stable >= (3 if a.retry else 1):
                            return
                    else:
                        stable = 0
                    prev = thumb
                    time.sleep(0.12)
                mark("UNSETTLED")

            def capture(tag):
                settle()
                if client.poll() is not None:
                    raise RuntimeError(f"client exited {client.returncode}")
                client.send_signal(signal.SIGSTOP)
                try:
                    cmd(["grim", "-l", "2", out / (tag + ".png")])
                finally:
                    client.send_signal(signal.SIGCONT)

            time.sleep(a.boot)
            if a.engine == "qt":
                if not qt_host(client.pid):
                    raise RuntimeError("Reference client must load Qt 6.12.1")
                print("Verified Qt 6.12.1", flush=True)
            capture("_start" + str(a.part))
            failures = []
            for tag, *steps in cases:
                (out / (tag + ".png")).unlink(missing_ok=True)
                mark(tag)
                try:
                    for s in steps:
                        if not s.startswith("then:"):
                            act(s)
                            if (
                                a.retry
                                and name != "osd"
                                and s.startswith(("k:", "key:", "type:", "do:dfiles"))
                            ):
                                time.sleep(0.24)
                    time.sleep(a.rest)
                    capture(tag)
                    for s in steps:
                        if s.startswith("then:"):
                            act(s[5:])
                    if any(s.startswith("then:") for s in steps):
                        time.sleep(0.55)
                except Exception as e:
                    failures.append(tag)
                    mark("ERROR " + str(e))
                    if client.poll() is not None:
                        raise
                print(name, a.engine, tag, flush=True)
            if failures:
                raise RuntimeError(f"Failed steps: {failures}")
        finally:
            for p in reversed(procs):
                if p.poll() is None:
                    p.terminate()
            for p in reversed(procs):
                try:
                    p.wait(3)
                except sp.TimeoutExpired:
                    p.kill()
                    p.wait()


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("out", type=Path)
    p.add_argument("group")
    p.add_argument("engine", choices=BIN)
    p.add_argument("--scale", type=float, choices=(1, 1.5, 2), default=1)
    p.add_argument("--variant", default="base")
    p.add_argument("--protocol", action="store_true")
    p.add_argument("--retry", action="store_true")
    p.add_argument("--part", type=int, default=0)
    p.add_argument("--parts", type=int, default=1)
    p.add_argument("--only", default=".")
    p.add_argument("--boot", type=float, default=5)
    p.add_argument("--rest", type=float, default=1.1)
    if not os.getenv("SWEEP_PRIVATE"):
        os.environ["SWEEP_PRIVATE"] = "1"
        os.execvp(
            "dbus-run-session",
            [
                "dbus-run-session",
                f"--config-file={HERE}/bus.conf",
                "--",
                sys.executable,
                *sys.argv,
            ],
        )
    run(p.parse_args())
