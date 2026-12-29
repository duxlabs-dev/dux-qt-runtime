# SPDX-License-Identifier: LGPL-3.0-only
"""Run the fixed motion walk against the stored Qt traces."""
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from walk import App, Walker, SPECS, WALK
from rig import wait
from motion.compare import compare


def inject(root, path, anchor, code, imports=""):
    file = root / (path + ".qml")
    src = file.read_text()
    if anchor not in src:
        raise ValueError(f"{path} lacks {anchor}")
    file.write_text(imports + src.replace(anchor, anchor + "\n" + code + "\n", 1))


class Motion(App):
    def start(self, spec):
        # The writable copy lives under {run} in both namespace layouts.
        root = self.run / "config"
        shutil.copytree(WALK / "src" / self.name, root)
        if self.name == "shell":
            inject(root, "Walk/Probe", "id: probe", """
    function enableDock() {
        let cfg = SettingsData.dockConfigs[0]
        SettingsData.updateDockConfig(cfg.id, {enabled:true, autoHide:true, magnification:true})
        return true
    }
    function showOSD() { Registry.osd.show(); return true }
""", "import qs.Common\n")
            inject(root, "Walk/Registry", "id: root", "property var osd: null")
            inject(root, "Widgets/DOSD", "id: root", """
    property QtObject observer: QtObject {
        Component.onCompleted: if (root.osdKind === "capsLock" || !Audit.Registry.osd)
            Audit.Registry.osd = root
    }
""", "import qs.Walk as Audit\n")
        env = dict(spec.get("env", {}), WALK_IPC=self.runtime, WAYLAND_DEBUG="client")
        super().start(dict(spec, config="{run}/config", env=env))

    def record(self):
        with self.fixture_file(self.dir / "film.log", "w") as log:
            self.camera = subprocess.Popen(self.host(["/usr/bin/python3", HERE / "film.py"]),
                                           env=self.client_env, cwd=self.dir, stdin=subprocess.DEVNULL,
                                           stdout=log, stderr=subprocess.STDOUT)
        self.copies.append(self.camera)
        wait("camera", lambda: (self.dir / "frames").exists() or self.camera.poll() is not None, 5)
        self.events = {}
        time.sleep(.55)

    def event(self, name, action, delay=1.6):
        if self.camera.poll() is not None:
            raise RuntimeError(f"lost camera, see {self.dir}/film.log")
        self.events[name] = time.monotonic() * 1000
        print(name, flush=True)
        action()
        time.sleep(delay)

    def call(self, command):
        def ipc():
            signal.alarm(10)
            try:
                with self.fixture_file(self.run / "ipc.in", "w") as f:
                    print(command, file=f)
                with self.fixture_file(self.run / "ipc.out", "r") as f:
                    print(f.read().strip(), flush=True)
            finally:
                signal.alarm(0)
        return ipc

    def shell(self):
        self.event("launcher-in", self.call("launcher open"), 2.2)
        self.event("launcher-out", self.call("launcher close"))
        self.event("control-center-in", self.call("control-center open"), 2.2)
        self.event("control-center-out", self.call("control-center hide"))
        self.event("notice", lambda: self.client("notify-send", "-a", "Walk", "-t", "15000", "First", "Message"))
        self.event("clear", self.call("notifications dismissAllPopups"))
        self.event("osd", lambda: self.ask("probes[0].showOSD()"), 2.9)
        self.ask("probes[0].enableDock()")
        time.sleep(1.3)
        self.move(960, 1199)
        time.sleep(1)
        self.event("magnify", lambda: self.move(960, 1162))
        self.move(800, 500)
        time.sleep(1.4)
        self.call("lock lock")()
        time.sleep(3)
        self.event("unlock", self.call("lock unlock"), 2.5)

    def files_walk(self):
        w = Walker(self)
        w.click("Pictures", kind="text", nth=-1)
        time.sleep(.5)
        self.event("folder", lambda: w.keys("enter"))
        self.check_folders()

    def calendar(self):
        self.key("m")
        self.move(1080, 620)
        time.sleep(.8)

        def swipe():
            for cmd in ("finger 140 0", "finger 130 0", "finger 120 0", "lift"):
                self.say(cmd)
        self.event("swipe", swipe)


def run(name):
    a = Motion(name, os.environ.get("MOTION_BUILD", "ours"), SPECS[name])
    print(a.dir, flush=True)
    try:
        a.ready()
        a.record()
        {"shell": a.shell, "files": a.files_walk, "calendar": a.calendar}[name]()
        a.events["end"] = time.monotonic() * 1000
        with a.fixture_file(a.dir / "events.json", "w") as f:
            json.dump(a.events, f)
        compare(a)
    finally:
        a.close()
        fd = os.open(a.run, os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            shutil.rmtree("config", dir_fd=fd)
        finally:
            os.close(fd)


if __name__ == "__main__":
    def timeout(*_):
        raise TimeoutError("IPC call")
    signal.signal(signal.SIGALRM, timeout)
    if len(sys.argv) > 1:
        run(sys.argv[1])
    else:
        for name in SPECS:
            subprocess.run([sys.executable, __file__, name], check=True)
