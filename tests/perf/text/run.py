"""What text costs the UI thread, next to Qt. On Linux, with Python and rustc; for Qt's half also PySide6.

    cargo build --release -p dux-conformance --example text_cost
    python tests/perf/text/run.py --fonts .../DCommon/assets/fonts [--qt .../venv/bin/python] [--rounds 8] [case ...]

Cases: `items` (1,000 without text), `labels`, `elided`, `list`, `plain`, `markdown` (50 kB each) and `typing` (in 1 MB).
`make` is from the text to its first frame, `step` one more: a key typed, or everything scrolled a little. Each number
is the least of the rounds after the first. `held` is what the case holds once at rest, `left` once it is gone again.

Qt draws into its Null RHI, and ours with whatever Vulkan there is: software Vulkan does part of its work on the thread
that is measured, and holds "graphics memory" that counts here. `UNDRAWN=1` leaves drawing out.
"""
import argparse, json, os, shutil, subprocess, sys, tempfile

from cores import fastest

HERE = os.path.dirname(os.path.abspath(__file__))
CASES = ("items", "labels", "elided", "list", "plain", "markdown", "typing")


def run(command, probe, counters):
    env = dict(os.environ, PROBE_COUNTERS=counters, LD_PRELOAD=probe)
    p = subprocess.run(command, env=env, capture_output=True, text=True, timeout=600)
    found = {}
    for line in p.stdout.splitlines():
        r = json.loads(line)
        found.setdefault(r["what"], []).append(r)
    if p.returncode or "left" not in found:
        sys.exit(f"{command[0]} failed\n{p.stderr[-2000:]}")
    return found


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("cases", nargs="*", metavar="case", help=", ".join(CASES))
    a.add_argument("--fonts", required=True, help="the folder with google-sans-flex/GoogleSansFlex.ttf")
    a.add_argument("--ours", default=os.path.join(HERE, "../../../target/release/examples/text_cost"))
    a.add_argument("--qt", help="a Python with PySide6")
    a.add_argument("--rounds", type=int, default=8)
    a = a.parse_args()
    if unknown := set(a.cases) - set(CASES):
        a.error(f"no case {', '.join(unknown)}")
    os.sched_setaffinity(0, fastest())
    with tempfile.TemporaryDirectory() as tmp:
        probe, qml, counters = (os.path.join(tmp, n) for n in ("probe.so", "Cost.qml", "counters"))
        subprocess.run(["rustc", "--edition=2024", "-O", "--crate-type=cdylib", "-o", probe,
                        os.path.join(HERE, "probe.rs")], check=True)
        shutil.copy(os.path.join(HERE, "Cost.qml"), qml)
        os.symlink(os.path.abspath(a.fonts), os.path.join(tmp, "fonts"))
        print(f"{'':20}{'ms':>9}{'allocs':>9}{'KB':>9}{'held KB':>9}{'left KB':>9}")
        for case in a.cases or CASES:
            both = {"ours": [os.path.abspath(a.ours)]} | ({"qt": [a.qt, os.path.join(HERE, "qt.py")]} if a.qt else {})
            for who, command in both.items():
                found = run([*command, qml, case, str(a.rounds)], probe, counters)
                least = lambda what, k: min(r[k] for r in found[what][1:] or found[what])
                for what in ("make", "step"):
                    if what in found:
                        row = f"{case:9}{what:6}{who:5}{least(what, 'ms'):9.3f}" + "".join(
                            f"{least(what, k):9.0f}" for k in ("allocs", "kb"))
                        if what == "make":
                            row += f"{least('rest', 'live_kb'):9.0f}{found['left'][-1]['live_kb']:9.0f}"
                        print(row, flush=True)


main()
