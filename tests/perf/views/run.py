#!/usr/bin/env python3
"""Counts the instructions views take a step: run.py BEFORE [AFTER] [CASE...]. See README.md."""
import argparse
import collections
import concurrent.futures
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
PARTS = {"Count", "Entry", "Line", "Named"}
STEPS = re.compile(r"^    steps: (\d+)$", re.M)


def perf_works():
    try:
        r = subprocess.run(["perf", "stat", "-x,", "-e", "instructions:u", "true"], capture_output=True, text=True)
    except OSError:
        return False
    return r.returncode == 0 and re.search(r"^\d+,", r.stderr, re.M) is not None


def count(way, runner, case, out):
    """The instructions of one run, and what it printed."""
    if way == "perf":
        tool = ["perf", "stat", "-x,", "-e", "instructions:u", "-o", str(out)]
    else:
        tool = [os.environ.get("VALGRIND", "valgrind"), "--tool=callgrind", f"--callgrind-out-file={out}"]
    r = subprocess.run([*tool, str(runner), "--one", str(case)], capture_output=True, text=True, timeout=300)
    if way == "perf":
        found = re.search(r"^(\d+),", out.read_text(), re.M)
    else:
        found = re.search(r"Collected : (\d+)", r.stderr)
    said = r.stdout.strip()
    if r.returncode or not found or not re.fullmatch(r"\d+ -?\d+ -?\d+", said):
        sys.exit(f"{runner} {case.name}: {said}\n{r.stderr[-1500:]}")
    return int(found[1]), said


def by_function(out):
    """Each function's own instructions in what callgrind wrote."""
    own, names, current, is_call = collections.Counter(), {}, "", False
    for line in out.read_text(errors="replace").splitlines():
        if m := re.match(r"(c?)fn=\((\d+)\)(?: (.*))?", line):
            called, number, name = m.groups()
            if name:
                names[number] = re.sub(r"('\d+|::h[0-9a-f]{16})+$", "", name)
            if not called:
                current = names[number]
        elif line.startswith("calls="):
            is_call = True
        elif line[:1].isdigit() or line[:1] in ("+", "-", "*"):
            # What a call costs belongs to the one that is called.
            if not is_call:
                own[current] += int(line.split()[-1])
            is_call = False
    return own


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("args", nargs="+", metavar="RUNNER|CASE", help="one or two builds of dux-conformance, then cases")
    p.add_argument("--way", choices=["perf", "valgrind"], help="perf if the system lets it count, else valgrind")
    p.add_argument("--rounds", type=int, help="the least of so many runs counts; else 3 with perf and 1 with valgrind")
    p.add_argument("--functions", type=int, metavar="N", default=0, help="the N functions that changed most, by case")
    o = p.parse_args()
    all_cases = sorted(f.stem for f in HERE.glob("*.qml") if f.stem not in PARTS)
    cases = [a for a in o.args if a in all_cases] or all_cases
    runners = [pathlib.Path(a).resolve() for a in o.args if a not in all_cases]
    if not 1 <= len(runners) <= 2 or not all(r.is_file() for r in runners):
        p.error("give one or two runners; cases are " + " ".join(all_cases))
    way = "valgrind" if o.functions else o.way or ("perf" if perf_works() else "valgrind")
    rounds = o.rounds or (3 if way == "perf" else 1)
    if way == "valgrind" and not shutil.which(os.environ.get("VALGRIND", "valgrind")):
        sys.exit("perf may not count here, and there is no valgrind. README.md says how to get one without root")

    with tempfile.TemporaryDirectory(prefix="views-") as tmp:
        tmp = pathlib.Path(tmp)
        steps = {}
        for kind in ("start", "steps"):
            (tmp / kind).mkdir()
            for f in HERE.glob("*.qml"):
                text = f.read_text()
                if m := STEPS.search(text):
                    steps[f.stem] = int(m[1])
                    text = STEPS.sub("    steps: 0", text) if kind == "start" else text
                (tmp / kind / f.name).write_text(text)
        jobs = {}
        with concurrent.futures.ThreadPoolExecutor(int(os.environ.get("JOBS", 4))) as pool:
            for n in range(rounds):
                for case in cases:
                    for r, runner in enumerate(runners):
                        # The start is a small part, and the same each time.
                        for kind in ("start", "steps") if n == 0 or way == "perf" else ("steps",):
                            out = tmp / f"{case}.{r}.{kind}.{n}"
                            jobs[case, r, kind, n] = pool.submit(count, way, runner, tmp / kind / f"{case}.qml", out)
        got = {k: j.result() for k, j in jobs.items()}

        def least(case, r, kind):
            return min(v[0] for k, v in got.items() if k[:3] == (case, r, kind))

        def apart(case, r):
            a = [got[case, r, "steps", n][0] for n in range(rounds)]
            return (max(a) - min(a)) / (min(a) - least(case, r, "start")) * 100

        def a_step(case, r):
            return (least(case, r, "steps") - least(case, r, "start")) / steps[case]

        print(f"instructions a step, counted by {way}")
        if len(runners) == 1:
            for case in cases:
                print(f"{case:14}{a_step(case, 0):12.0f}" + (f"   runs {apart(case, 0):.2f} % apart" if rounds > 1 else ""))
            return
        print(f"{'':14}{'before':>12}{'after':>12}{'change':>10}" + (f"{'runs apart':>12}" if rounds > 1 else ""))
        for case in cases:
            before, after = a_step(case, 0), a_step(case, 1)
            ends = [got[case, r, "steps", 0][1] for r in (0, 1)]
            note = "" if ends[0] == ends[1] else f"   ends elsewhere: {ends[0]} | {ends[1]}"
            far = f"{max(apart(case, 0), apart(case, 1)):11.2f}%" if rounds > 1 else ""
            print(f"{case:14}{before:12.0f}{after:12.0f}{(after / before - 1) * 100:+9.2f}%{far}{note}")
        for case in cases if o.functions else ():
            one = []
            for r in (0, 1):
                own = by_function(tmp / f"{case}.{r}.steps.0")
                own.subtract(by_function(tmp / f"{case}.{r}.start.0"))
                one.append(own)
            print(f"\n{case}: own instructions a step, by function")
            most = sorted(one[0].keys() | one[1].keys(), key=lambda f: -abs(one[1][f] - one[0][f]))
            for f in most[: o.functions]:
                was, now = one[0][f] / steps[case], one[1][f] / steps[case]
                print(f"{was:10.0f}{now:10.0f}{now - was:+9.0f}  {f[:120]}")


if __name__ == "__main__":
    main()
