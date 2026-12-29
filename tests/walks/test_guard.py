import json
import os
import socket
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import rig
import sandbox
from specs import SPECS


def opt_out(value):
    env = {k: v for k, v in os.environ.items() if k != "WALK_NO_NAMESPACES"}
    return patch.dict(os.environ, env if value is None else env | {"WALK_NO_NAMESPACES": value}, clear=True)


class Isolation(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        base = Path(tmp.name)
        self.run = base / "run"
        self.other = base / "other"
        self.run.mkdir()
        self.other.mkdir()
        self.marker = self.other / "marker"
        self.marker.write_text("outside")
        (self.run / "link").symlink_to(self.other)

    def test_refuse_before_prepare(self):
        for name in SPECS:
            with self.subTest(name=name), patch.object(sandbox, "GUARD", self.other / "missing"):
                with self.assertRaises(RuntimeError):
                    rig.App(name, "qt", {"prepare": lambda _: self.fail("prepared an unguarded walk")})

    def test_random_requires_both(self):
        for name in SPECS:
            for missing in ("GUARD", "BWRAP"):
                with self.subTest(name=name, missing=missing), patch.object(sandbox, missing, self.other / "missing"):
                    with self.assertRaises(RuntimeError):
                        rig.App(name, "qt", SPECS[name], random=True)

    def test_scripted_steps_without_bubblewrap_need_the_opt_out(self):
        refused = {"prepare": lambda _: self.fail("prepared an unguarded walk")}
        with patch.object(sandbox, "GUARD", Path("/usr/bin/true")), patch.object(sandbox, "BWRAP", self.other / "missing"):
            for value in (None, "", "0"):
                for name in SPECS:
                    with self.subTest(value=value, name=name), opt_out(value):
                        with self.assertRaisesRegex(RuntimeError, "missing executable .*/missing"):
                            rig.App(name, "qt", refused)
            with opt_out("1"):
                self.assertFalse(sandbox.require_guard())

    def test_namespaces_are_the_default(self):
        with patch.object(sandbox, "GUARD", Path("/usr/bin/true")), patch.object(sandbox, "BWRAP", Path("/usr/bin/true")):
            for value in (None, "", "0"):
                with self.subTest(value=value), opt_out(value):
                    self.assertTrue(sandbox.require_guard(random=True))

    def test_opt_out_refuses_random_walks_before_generating_steps(self):
        import walk
        with opt_out("1"), patch.object(sandbox, "GUARD", Path("/usr/bin/true")):
            with self.assertRaisesRegex(RuntimeError, "random and long"):
                walk.main("files_random:invalid")
            for name in SPECS:
                with self.subTest(name=name), self.assertRaisesRegex(RuntimeError, "random and long"):
                    rig.App(name, "qt", SPECS[name], random=True)

    def test_landlock_report(self):
        result = subprocess.run([sandbox.GUARD, self.run, "--check"], capture_output=True, text=True, check=True)
        self.assertIn("Landlock ABI", result.stdout)
        for capability in ("TCP", "abstract", "signals", "pathname"):
            self.assertIn(capability, result.stdout)

    def test_kernel_refusal_never_falls_back(self):
        for name in SPECS:
            result = subprocess.CompletedProcess([], 1, "", "namespace unavailable")
            with self.subTest(name=name), tempfile.TemporaryDirectory() as tmp, patch.object(rig, "WALK", Path(tmp)), \
                    patch.object(subprocess, "run", return_value=result), patch.object(subprocess, "Popen") as start:
                with self.assertRaisesRegex(RuntimeError, "namespace unavailable"):
                    rig.App(name, "qt", {"prepare": lambda _: self.fail("prepared an unguarded walk")})
                start.assert_not_called()

    def test_launch_boundary(self):
        for name in SPECS:
            for plain in (False, True):
                app = rig.App.__new__(rig.App)
                app.full = True
                app.name, app.runtime, app.dir = name, "qt", self.run
                app.run, app.home, app.display = self.run / "run", self.run / "home/walk", Path("wayland-1")
                with self.subTest(name=name, plain=plain), patch.object(rig, "PLAIN", plain), patch.object(subprocess, "Popen") as start:
                    app.start(SPECS[name])
                    cmd = start.call_args.args[0]
                    start.call_args.kwargs["stdout"].close()
                    self.assertEqual(cmd[0], str(sandbox.BWRAP))
                    self.assertIn("--unshare-all", cmd)
                    self.assertEqual(cmd.count("--bind"), 1)
                    self.assertEqual(cmd[cmd.index("--bind") + 1], str(self.run))
                    for i, arg in enumerate(cmd):
                        if arg == "--ro-bind":
                            self.assertNotIn(cmd[i + 1], ("/", "/run", "/var", str(rig.WALK), str(rig.WALK / "runs")))
                    self.assertTrue(cmd[cmd.index("--") + 1].endswith("/bin/walkguard"))
                    self.assertTrue(cmd[cmd.index("--", cmd.index("--") + 1) + 1].endswith("/inside.sh"))

    def test_paths(self):
        app = rig.App.__new__(rig.App)
        app.name, app.home, app.inside = "files", self.run, {"home": "/home/walk"}
        for bad in ("/home", "/home/walk2", "/home/walk/../other", "/home/walk/link", "", None):
            with self.subTest(bad=bad), patch.object(app, "query", return_value=json.dumps([["/home/walk"], ["/home/walk", bad]])):
                with self.assertRaises(RuntimeError):
                    app.check_folders()
        with patch.object(app, "query", return_value=json.dumps([["/home/walk"]])):
            app.check_folders()
        for missing in ([], {"error": "probe failed"}, [[]]):
            with patch.object(app, "query", return_value=json.dumps(missing)), self.assertRaises(RuntimeError):
                app.check_folders()

    def exercise(self, name, full, runtime="qt"):
        # A grandchild, including the copy-and-unlink fallback of a trash move.
        script = """
            echo inside > own
            if cat link/marker; then exit 1; fi
            if echo bad > link/marker; then exit 2; fi
            if echo bad > ../other/new; then exit 3; fi
            if mv ../other/marker ../other/renamed; then exit 4; fi
            mkdir -p Trash/files
            if mv ../other/marker Trash/files; then exit 5; fi
            if rm ../other/marker; then exit 6; fi
            if mv own ../other/trashed; then exit 10; fi
        """
        if full:
            script += """
                test ! -e /run/user && test ! -e /run/systemd && test ! -e /var/run/docker.sock || exit 7
                python3 -c 'import os, socket
for path in (f"/run/user/{os.getuid()}/bus", "/run/dbus/system_bus_socket", "/var/run/dbus/system_bus_socket"):
    assert socket.socket(socket.AF_UNIX).connect_ex(path) != 0'
                test -S "$XDG_RUNTIME_DIR/bus" && test -S "$XDG_RUNTIME_DIR/system-bus" || exit 8
                test "$DBUS_SESSION_BUS_ADDRESS" = "unix:path=$XDG_RUNTIME_DIR/bus"
                test "$DBUS_SYSTEM_BUS_ADDRESS" = "unix:path=$XDG_RUNTIME_DIR/system-bus"
                python3 -c 'import socket; socket.socket(socket.AF_UNIX).connect("bus")'
                if python3 -c 'import socket; socket.socket(socket.AF_UNIX).connect("../other/socket")'; then exit 9; fi
            """
        env = {"PATH": "/usr/bin:/bin", "HOME": str(self.run), "XDG_RUNTIME_DIR": str(self.run),
               "RIG": str(rig.HERE), "WALK": str(rig.WALK)}
        program = ["/bin/sh", "-ec", 'sh -ec "$1"', "guard", script]
        if full:
            program = [rig.HERE / "inside.sh", "", "", "", *program]
        cmd = sandbox.guarded(self.run, name, runtime, program, self.run, full=full)
        subprocess.run(cmd, cwd=self.run, env=env, check=True, capture_output=True, timeout=15)
        self.assertEqual((self.run / "own").read_text(), "inside\n")
        self.assertEqual(self.marker.read_text(), "outside")
        self.assertEqual(sorted(p.name for p in self.other.iterdir()), ["marker", "socket"] if full else ["marker"])
        self.assertFalse((self.run / "Trash/files/marker").exists())

    def test_filesystem(self):
        for name in SPECS:
            for runtime in ("qt", "ours"):
                with self.subTest(name=name, runtime=runtime):
                    self.exercise(name, False, runtime)

    def test_stop_after_first_escape(self):
        from threading import Event
        from unittest.mock import Mock
        import walk
        app = Mock()
        app.windows.return_value = []
        app.log.return_value = []
        app.check_folders.side_effect = [None, RuntimeError("escaped")]
        stop, next_step = Event(), Mock()
        with patch.object(walk, "App", return_value=app):
            result = walk.run("files", "qt", [("up", Mock()), ("delete", next_step)], self.run, None, stop=stop)
        self.assertIn("escaped", result[-1]["problem"])
        next_step.assert_not_called()
        self.assertTrue(stop.is_set())
        app.close.assert_called_once()

    def test_prefix_cannot_restore_host_services(self):
        for path in ("/", "/run", "/run/user/1000", "/var/run", "/proc", "/sys", sandbox.WALK, sandbox.WALK / "runs"):
            with self.subTest(path=path), self.assertRaises(ValueError):
                sandbox.dependency(Path(path))

    def test_host_steps_do_not_follow_fixture_links(self):
        app = rig.App.__new__(rig.App)
        app.dir = self.run
        (self.run / "direct").symlink_to(self.marker)
        for file in ("direct", "link/marker"):
            with self.assertRaises(OSError):
                app.fixture_file(self.run / file, "w", parents=True)
        self.assertEqual(self.marker.read_text(), "outside")
        with app.fixture_file(self.run / "nested/file", "w", parents=True) as f:
            f.write("inside")
        self.assertEqual((self.run / "nested/file").read_text(), "inside")

    def test_private_buses(self):
        env = {"HOME": str(self.run), "XDG_RUNTIME_DIR": str(self.run), "PATH": "/usr/bin:/bin",
               "WALK": str(rig.WALK), "RIG": str(rig.HERE)}
        script = """
            test "$DBUS_SESSION_BUS_ADDRESS" = "unix:path=$XDG_RUNTIME_DIR/bus"
            test "$DBUS_SYSTEM_BUS_ADDRESS" = "unix:path=$XDG_RUNTIME_DIR/system-bus"
            for bus in session system; do
                dbus-send --"$bus" --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.GetId
            done
        """
        program = [rig.HERE / "inside.sh", "", "", "", "/bin/sh", "-ec", script]
        cmd = sandbox.guarded(self.run, "calendar", "qt", program, self.run, full=False, watch=True)
        with subprocess.Popen(cmd, cwd=self.run, env=env, stdin=subprocess.PIPE) as p:
            self.assertEqual(p.wait(timeout=10), 0, (self.run / "program.log").read_text())
        ids = [line for line in (self.run / "program.log").read_text().splitlines() if "string " in line]
        self.assertEqual(len(set(ids)), 2)

    def test_scoped_connections(self):
        # Exercise only our own sockets. Landlock alone cannot block a known
        # AF_UNIX pathname, even in a directory whose files it cannot read.
        report = subprocess.check_output([sandbox.GUARD, self.run, "--check"], text=True)
        abi = int(report.split()[2].rstrip(","))
        with socket.socket(socket.AF_UNIX) as path, socket.socket(socket.AF_UNIX) as abstract, socket.socket() as tcp:
            path.bind(str(self.other / "service"))
            abstract.bind("\0walk-test-" + str(os.getpid()))
            tcp.bind(("127.0.0.1", 0))
            for listener in (path, abstract, tcp):
                listener.listen()
            code = f"""
import socket
def connects(family, address):
    with socket.socket(family) as client:
        client.settimeout(1)
        return client.connect_ex(address) == 0
assert connects(socket.AF_UNIX, {path.getsockname()!r})
assert connects(socket.AF_UNIX, {abstract.getsockname()!r}) == {abi < 6}
assert connects(socket.AF_INET, {tcp.getsockname()!r}) == {abi < 4}
"""
            subprocess.run([sandbox.GUARD, self.run, "--", "/usr/bin/python3", "-I", "-c", code],
                           cwd=self.run, env={}, check=True)

    def test_reap_detached_process(self):
        cmd = [sandbox.GUARD, self.run, "--watch", "/bin/sh", "-ec", "setsid sleep 10 & echo $!; wait"]
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, env={"PATH": "/usr/bin:/bin"}) as p:
            pid = int(p.stdout.readline())
            p.stdin.close()
            self.assertEqual(p.wait(timeout=5), 0)
            self.assertFalse(Path(f"/proc/{pid}").exists())

    @unittest.skipUnless(sandbox.namespaces_wanted(), "WALK_NO_NAMESPACES=1 leaves Landlock alone")
    def test_namespace(self):
        with socket.socket(socket.AF_UNIX) as listener:
            listener.bind(str(self.other / "socket"))
            listener.listen()
            for name in SPECS:
                with self.subTest(name=name):
                    self.run = self.other.parent / name
                    self.run.mkdir()
                    (self.run / "link").symlink_to(self.other)
                    self.exercise(name, True)
