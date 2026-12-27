#!/usr/bin/env python3
"""failures.py CONFIG : what the shell does when something breaks. Its config is that of dux-shell.

See README.md. The same with the Qt runtime, to compare: --runtime dux-qt-runtime --env QT_QPA_PLATFORM=wayland.
"""
import argparse
import os
import random
import re
import signal
import sys
import time

sys.dont_write_bytecode = True
from soak import Shell
from stage import Program, Stage, parse


def lines(text, pattern, most=3):
    found = [re.sub(r"\x1b\[\d*m", "", line).strip() for line in text.splitlines() if re.search(pattern, line)]
    return [line[:200] for line in dict.fromkeys(found)][:most]


class Failures:
    def __init__(self, options):
        self.options, self.results = options, []

    def fresh(self):
        """A stage with the program not started yet."""
        self.stage = stage = Stage(self.options)
        try:
            stage.take_config(self.source)
            self.shell = Shell(stage)
            self.shell.prepare()
            stage.start_backend()
        except BaseException:
            stage.close()
            raise

    def begin(self):
        self.shell.program = self.program = Program(self.stage)
        time.sleep(3)

    def opens(self, target, *words):
        """Whether a popup of the shell opens: its answer to the call, and the program is still there."""
        said = self.shell.call(target, "open", *words)
        time.sleep(1)
        self.program.check()
        self.shell.call(target, "hide" if target == "control-center" else "close")
        time.sleep(0.3)
        self.program.check()
        return said

    # Each gives what the program said, and raises when it didn't go on.

    def popup_error(self):
        """An error in one popup's document while it runs, and a mistake in another's text."""
        broken = self.stage.config / "Modules/Notepad/Notepad.qml"
        text = broken.read_text()
        broken.write_text(text.replace("Component.onCompleted: {", "Component.onCompleted: {\n nothing.here();", 1)
                          if "Component.onCompleted: {" in text else text.replace("{", "{\nproperty int n: nothing.here", 1))
        other = self.stage.config / "Modals/ProcessListModal.qml"
        other.write_text(other.read_text().replace("{", "{\n    noSuchProperty: 1\n", 1))
        self.begin()
        for target in ("notepad", "processlist"):
            try:
                self.opens(target)
            except RuntimeError:
                self.program.check()
        said = self.program.said()
        self.opens("notepad")
        self.opens("control-center")
        found = lines(said + self.program.said(), r"nothing|noSuchProperty")
        assert any("nothing" in f for f in found) and any("noSuchProperty" in f for f in found), "it says nothing"
        return found

    def gpu_lost(self):
        """The graphics driver is reset."""
        self.begin()
        self.opens("notepad")
        self.program.said()
        if not self.options.census:
            return None
        self.program.census("lose gpu")
        self.opens("notepad")
        self.opens("dash", "overview")
        said = self.program.said()
        assert "gave no image" not in said, said[-500:]
        return lines(said, "GPU")

    def read_only(self):
        """Nothing can be written below the home folder: the disk is full."""
        cache = self.stage.home / ".cache"
        for folder in (cache, self.stage.home / ".config", self.stage.home):
            folder.chmod(0o500)
        self.begin()
        self.opens("notepad")
        self.opens("dash", "wallpaper")
        return lines(self.program.said(), r"ermission|annot (write|create)|ailed to (write|create|save)")

    def corrupt(self):
        """Every file of the cache is cut, emptied or changed between two starts."""
        self.begin()
        self.opens("notepad")
        self.opens("control-center")
        time.sleep(3)
        self.stage.end("program")
        chance, files = random.Random(1), 0
        for path in sorted(p for p in (self.stage.home / ".cache").rglob("*") if p.is_file() and not p.is_symlink()):
            data = bytearray(path.read_bytes())
            how = chance.randrange(4)
            if how == 0:
                data = data[:len(data) // 2]
            elif how == 1:
                data = bytearray()
            elif how == 2:
                for _ in range(1 + len(data) // 500):
                    if data:
                        data[chance.randrange(len(data))] ^= 1 << chance.randrange(8)
            else:
                data = bytearray(chance.randbytes(len(data)))
            # Written anew: a unit in use is mapped, and nobody writes to those.
            path.unlink()
            path.write_bytes(data)
            files += 1
        assert files, "there was no cache to damage"
        self.begin()
        self.opens("notepad")
        self.opens("control-center")
        return [f"{files} files", *lines(self.program.said(), "cache|corrupt", 2)]

    def compositor(self):
        """The compositor crashes, and another starts."""
        self.begin()
        self.program.said()
        self.stage.end("sway", signal.SIGKILL)
        code = self.program.process.wait(15)
        said = [f"ends with {code}", *lines(self.program.said(), "ayland|compositor|onnection")]
        self.stage.start_sway()
        self.begin()
        self.opens("notepad")
        return said

    SCENES = ["popup_error", "gpu_lost", "read_only", "corrupt", "compositor"]

    def run(self, names):
        self.source, bad = self.options.config, False
        for name in names:
            began = time.monotonic()
            self.fresh()
            try:
                said = getattr(self, name)()
                outcome = "not tried" if said is None else "goes on"
            except Exception as e:  # noqa: BLE001
                said, outcome, bad = [f"{type(e).__name__}: {e}"], "FAILS", True
            finally:
                self.stage.close()
            print(f"{name}: {outcome} ({time.monotonic() - began:.0f} s)")
            for line in said or []:
                print(f"    {line}", flush=True)
        return bad


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--census", action="store_true", help="the runtime was built with that feature")
    parser.add_argument("--scenes", nargs="+", default=Failures.SCENES, choices=Failures.SCENES)
    parser.add_argument("--env", nargs="+", help="NAME=value for the program")
    parser.add_argument("--core", type=int)
    parser.add_argument("--keep", action="store_true")
    options = parse(parser)
    if options.core is not None:
        os.sched_setaffinity(0, {options.core})
    os.nice(10)
    options.app = Shell
    return Failures(options).run(options.scenes)


if __name__ == "__main__":
    sys.exit(main())
