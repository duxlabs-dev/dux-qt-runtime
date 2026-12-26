"""Run generated lifecycle probes in separate processes, including Qt if requested."""
import argparse
import os
from pathlib import Path
import resource
import subprocess
import sys
import tempfile


def check(command, path, env):
    try:
        p = subprocess.run([*command, "--one", path], env=env, timeout=8,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    except subprocess.TimeoutExpired:
        return "timeout"
    if p.returncode or b"finished true" not in p.stdout.splitlines() or b"panicked at" in p.stdout:
        return f"exit {p.returncode} " + p.stdout[-500:].decode(errors="replace").strip()
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qt", action="store_true", help="also run Qt using this Python")
    args = parser.parse_args()
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug"
    commands = {"Rune": [target / "dux-conformance"]}
    if args.qt:
        from PySide6.QtCore import qVersion
        commands["Qt " + qVersion()] = [sys.executable, Path(__file__).with_name("record.py")]
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HOME=home, QT_QPA_PLATFORM="offscreen", TZ="UTC")
        folder = Path(home) / "cases"
        subprocess.run([target / "examples/edges", folder], env=env, check=True)
        cases = sorted(folder.glob("*.qml"))
        if not cases:
            sys.exit("no cases generated")
        for name, command in commands.items():
            failed = 0
            for path in cases:
                error = check(command, path, env)
                if error:
                    failed += 1
                    print(name, path.stem, error, flush=True)
            print(f"{name}: {len(cases) - failed}/{len(cases)} completed", flush=True)
            if name == "Rune":
                rune_failed = failed
        return bool(rune_failed)


if __name__ == "__main__":
    sys.exit(main())
