#!/usr/bin/env python3
"""Compare Linux AT-SPI with Qt 6.12.1. Run in a nested headless compositor.

    python3 tests/atspi/compare.py --record /path/to/qt-venv/bin/python
    python3 tests/atspi/compare.py target/release/dux-qt-runtime

The runner uses system Python with python3-dbus and python3-gi. It starts a
private D-Bus session, accessibility registry, temporary HOME and Xvfb for
Qt. Pass the absolute socket of the test compositor in WAYLAND_DISPLAY.
"""
import difflib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
QML = HERE / "fields.qml"
OUT = QML.with_suffix(".out")
ATSPI = "org.a11y.atspi."
ROOT = "/org/a11y/atspi/accessible/root"


def qt():
    from PySide6.QtCore import QUrl, qVersion
    from PySide6.QtGui import QGuiApplication
    from PySide6.QtQml import QQmlApplicationEngine

    assert qVersion() == "6.12.1"
    app = QGuiApplication([])
    engine = QQmlApplicationEngine()
    engine.load(QUrl.fromLocalFile(str(QML)))
    assert engine.rootObjects()
    app.exec()


def read(bus, app):
    import dbus
    from gi.repository import GLib

    def wait(ms):
        if app.poll() is not None:
            raise RuntimeError("test window exited")
        loop = GLib.MainLoop()
        GLib.timeout_add(ms, lambda: loop.quit())
        loop.run()

    address = bus.get_object("org.a11y.Bus", "/org/a11y/bus").GetAddress(dbus_interface="org.a11y.Bus")
    conn = dbus.bus.BusConnection(address)

    def obj(owner, path):
        return conn.get_object(owner, path, introspect=False)

    def interface(o, kind):
        return dbus.Interface(o, ATSPI + kind)

    def prop(o, field, kind="Accessible"):
        return o.Get(ATSPI + kind, field, dbus_interface="org.freedesktop.DBus.Properties")

    def children(o):
        return [obj(*pair) for pair in interface(o, "Accessible").GetChildren()]

    registry = obj(ATSPI + "Registry", ROOT)
    for _ in range(100):
        wait(50)
        program = next((o for o in children(registry) if prop(o, "Name") == "accessible-demo"), None)
        if program and children(program):
            break
    else:
        raise RuntimeError("application missing from the accessibility bus")

    def walk(o):
        yield o
        for child in children(o):
            yield from walk(child)

    def items():
        return {str(prop(o, "Name")): o for o in walk(program)}

    yield "name " + prop(program, "Name")
    fields = items()
    for name in ("single", "editor", "multi"):
        bits = interface(fields[name], "Accessible").GetState()[0]
        yield f"{name} multiline={bool(bits & 1 << 17)} singleline={bool(bits & 1 << 26)}"

    showing = []

    def changed(state, value, *args, path=None, sender=None):
        if state == "showing" and sender == program.bus_name:
            showing.append((path, int(value)))

    conn.add_signal_receiver(changed, signal_name="StateChanged", dbus_interface=ATSPI + "Event.Object",
                             path_keyword="path", sender_keyword="sender")
    reg = obj(ATSPI + "Registry", "/org/a11y/atspi/registry")
    interface(reg, "Registry").RegisterEvent("object:state-changed:showing", dbus.Array([], signature="s"), "")

    def press(button):
        assert interface(items()[button], "Action").DoAction(dbus.Int32(0))
        wait(300)

    press("Open")
    done = items()["Done"]
    parent = prop(done, "Parent")[1]
    paths = {done.object_path: "button", parent: "popup"}
    press("Done")
    for path, state in showing:
        if path in paths:
            yield f"showing {paths[path]} {state}"
    press("Rename")
    yield "name " + prop(program, "Name")
    for who in ("single", "editor"):
        field = fields[who]
        edit = interface(field, "EditableText")
        text = interface(field, "Text")
        for method, args in [
            ("InsertText", (1, "Hello", 2)), ("CopyText", (0, 2)), ("PasteText", (2,)),
            ("CutText", (1, 3)), ("DeleteText", (0, 1)), ("PasteText", (0,)),
            ("SetTextContents", ("aé🤗bc",)), ("InsertText", (4, "X", 1)),
            ("DeleteText", (2, 4)),
        ]:
            result = getattr(edit, method)(*(dbus.Int32(v) if isinstance(v, int) else v for v in args))
            wait(180)
            value = str(text.GetText(dbus.Int32(0), dbus.Int32(-1)))
            caret = prop(field, "CaretOffset", "Text")
            # AT-SPI has no answer to CopyText. Qt sends one.
            done = "" if method == "CopyText" else f"{int(result)} "
            yield f"{who} {method} {done}{value!r} {caret}"


def session(executable, record):
    import dbus
    from dbus.mainloop.glib import DBusGMainLoop

    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    status = bus.get_object("org.a11y.Bus", "/org/a11y/bus")
    status.Set("org.a11y.Status", "IsEnabled", dbus.Boolean(True), dbus_interface="org.freedesktop.DBus.Properties")
    if record:
        command = [executable, __file__, "--qt"]
        os.environ.update(QT_LINUX_ACCESSIBILITY_ALWAYS_ON="1", QT_QPA_PLATFORM="xcb", QT_QUICK_BACKEND="software")
    else:
        command = [executable, "--no-color", "-p", QML]
    with subprocess.Popen(command) as app:
        try:
            actual = "".join(line + "\n" for line in read(bus, app))
        finally:
            app.terminate()
            try:
                app.wait(5)
            except subprocess.TimeoutExpired:
                app.kill()
    if record:
        OUT.write_text(actual)
    elif actual != OUT.read_text():
        raise SystemExit("".join(difflib.unified_diff(OUT.read_text().splitlines(True), actual.splitlines(True),
                                                      "Qt", "Rune")))
    print(actual, end="")


def run():
    record = sys.argv[1] == "--record"
    display = os.environ.get("WAYLAND_DISPLAY", "")
    if not record and not Path(display).is_absolute():
        raise SystemExit("Set WAYLAND_DISPLAY to the absolute socket of a nested test compositor")
    with tempfile.TemporaryDirectory() as home:
        # Do not activate desktop portals or mount GVfs in the test home.
        services = Path(home) / "share/dbus-1/services"
        services.mkdir(parents=True)
        for name in ("org.a11y.Bus.service", "ca.desrt.dconf.service"):
            (services / name).symlink_to(Path("/usr/share/dbus-1/services") / name)
        config = Path(home) / "session.conf"
        config.write_text(f"""<busconfig>
          <type>session</type><listen>unix:tmpdir={home}</listen>
          <servicedir>{services}</servicedir>
          <policy context="default">
            <allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/>
          </policy>
        </busconfig>""")
        env = dict(PATH=os.environ["PATH"], HOME=home, XDG_RUNTIME_DIR=home, WAYLAND_DISPLAY=display,
                   QT_QUICK_CONTROLS_STYLE="Basic", LP_NUM_THREADS="3")
        if "VK_DRIVER_FILES" in os.environ:
            env["VK_DRIVER_FILES"] = os.environ["VK_DRIVER_FILES"]
        command = ["dbus-run-session", f"--config-file={config}", "--", "xvfb-run", "-a", sys.executable, __file__, "--bus", *sys.argv[1:]]
        raise SystemExit(subprocess.call(command, env=env))


if __name__ == "__main__":
    if sys.argv[1] == "--qt":
        qt()
    elif sys.argv[1] == "--bus":
        session(sys.argv[-1], sys.argv[2] == "--record")
    else:
        run()
