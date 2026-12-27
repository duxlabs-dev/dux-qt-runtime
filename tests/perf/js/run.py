"""What the apps' JavaScript costs, next to Qt with its JIT. Needs Python; for Qt's half PySide6.

    cargo build --release -p dux-conformance --example js_cost
    python tests/perf/js/run.py [--qt .../venv/bin/python] [case ...]

Each case is a function in the shape of one that a shell, a file manager or a calendar runs often. `us` is the least CPU
time of a call in twelve rounds, `MB` the most memory the process had beyond one that only loads the file. Both have to
come to the same results.
"""
import argparse, json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "text"))
CASES = ("events", "agenda", "layout", "callbacks", "search", "sort", "group", "assign", "format", "translate", "regexp",
         "json", "dates", "hours", "math", "loops")


def run(command, case):
    p = subprocess.Popen([*command, os.path.join(HERE, "Cases.qml"), case], stdout=subprocess.PIPE, text=True)
    out = p.stdout.read()
    _, status, usage = os.wait4(p.pid, 0)
    if status:
        sys.exit(f"{command[0]} failed at {case}")
    # Kilobytes, but bytes on macOS.
    return json.loads(out) if out.strip() else {}, usage.ru_maxrss / (2**20 if sys.platform == "darwin" else 2**10)


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("cases", nargs="*", metavar="case", help=", ".join(CASES))
    a.add_argument("--ours", default=os.path.join(HERE, "../../../target/release/examples/js_cost"))
    a.add_argument("--qt", help="a Python with PySide6")
    a = a.parse_args()
    if unknown := set(a.cases) - set(CASES):
        a.error(f"no case {', '.join(unknown)}")
    if hasattr(os, "sched_setaffinity"):
        from cores import fastest
        os.sched_setaffinity(0, fastest())
    both = {"ours": [os.path.abspath(a.ours)]} | ({"qt": [a.qt, os.path.join(HERE, "qt.py")]} if a.qt else {})
    empty = {who: run(command, "nothing")[1] for who, command in both.items()}
    print(f"{'':10}" + "".join(f"{who + ' us':>10}{'MB':>7}" for who in both) + (f"{'ratio':>8}" if a.qt else ""))
    wrong = False
    for case in a.cases or CASES:
        got = {who: run(command, case) for who, command in both.items()}
        row = f"{case:10}" + "".join(f"{r['us']:10.2f}{peak - empty[who]:7.1f}" for who, (r, peak) in got.items())
        if a.qt:
            row += f"{got['ours'][0]['us'] / got['qt'][0]['us']:8.2f}"
            if got["ours"][0]["result"] != got["qt"][0]["result"]:
                wrong = True
                row += f"  ours {got['ours'][0]['result']}, Qt {got['qt'][0]['result']}"
        print(row, flush=True)
    sys.exit(wrong)


main()
