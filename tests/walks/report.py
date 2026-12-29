"""report.py news|states|logs|travel|end WALK:PART [...]: reads the latest run of a walk again.

news WALK:PART [LINES]     per step only the differences that weren't there in the step before
states WALK:PART FROM TO   the windows, focus and first texts of both sides
logs WALK:PART [LINES]     what both sides logged, side by side
travel WALK:PART [PIXELS]  the views that scrolled further on one side within a step, by more than 5 % and PIXELS
end WALK:PART [LINES]      where they parted for good, and what differs after the last step
"""
import json, re, sys
from walk import WALK, compare

NOISE = re.compile(r"text=\d+% |text=memory |text=refresh|StatusNotifierItem|statusitem|[0-9a-f]{8}-[0-9a-f]{4}|العربية|Български|עברית")


def latest(name):
    runs = (WALK / "out").glob(name.replace(":", "-") + "-*/states.json")
    d = json.loads(max(runs, key=lambda p: p.stat().st_mtime).read_text())
    return d["qt"], d["ours"]


def news(qt, ours, n=8):
    last = set()
    for i, (step, found) in enumerate(compare(qt, ours)):
        found = [f for f in found if not NOISE.search(f)]
        new, last = [f for f in found if f not in last], set(found)
        if new:
            print(f"{i:3} {step}: {len(new)}", *("     " + l[:190] for l in new[:n]), sep="\n")


def travel(qt, ours, least=8):
    def views(step):
        found = {}
        for w in step["windows"]:
            for i in w["items"]:
                if i["kind"] == "flick": found.setdefault((w["where"], *map(round, i["box"])), i["at"])
        return found
    sides = [[views(step) for step in r] for r in (qt, ours)]
    for n in range(1, min(len(qt), len(ours))):
        moved = [{k: [b - a for a, b in zip(r[n - 1][k], r[n][k])] for k in r[n].keys() & r[n - 1].keys()} for r in sides]
        for k in moved[0].keys() & moved[1].keys():
            a, b = moved[0][k], moved[1][k]
            if any(abs(x - y) > max(least, 0.05 * abs(x)) for x, y in zip(a, b)):
                print(f"{n:3} {qt[n]['step']}: {k} qt {[round(x) for x in a]} ours {[round(x) for x in b]} from {sides[0][n - 1][k]} {sides[1][n - 1][k]}")


def states(qt, ours, first, last):
    for i in range(first, last + 1):
        for side, r in (("qt", qt[i]), ("ours", ours[i])):
            print(i, side, r["step"], r["problem"][:40])
            for w in r["windows"]:
                texts = [t["text"][:14] for t in w["items"] if t["kind"] == "text"][:4]
                print("    ", w["where"], w["title"][:10], w["size"], "active" if w["active"] else "-", (w["focus"] or {}).get("box"), len(w["items"]), texts)


def logs(qt, ours, n=26):
    for q, o in zip(qt, ours):
        print("##", q["step"], q["problem"], o["problem"])
        a, b = ([l.split("qml:")[-1].strip()[-70:] for l in r["log"]][-n:] for r in (q, o))
        for i in range(max(len(a), len(b))):
            print(f"{a[i] if i < len(a) else '':70}|{b[i] if i < len(b) else ''}")


def end(qt, ours, n=20):
    all = [(step, [f for f in found if not NOISE.search(f) and not f.startswith("log ")]) for step, found in compare(qt, ours)]
    parted = None
    for i in reversed(range(len(all))):
        if not all[i][1]:
            break
        parted = i
    seen = {f for _, found in all for f in found if f.startswith("problem")}
    print(f"{len(all)} steps, {sum(bool(f) for _, f in all)} differ, " + ("same at the end" if parted is None else f"parted at {parted} {all[parted][0]}"), *seen, sep="\n   ")
    if parted is not None:
        print(*("     " + l[:190] for l in [*all[parted][1][:n], "-- end", *all[-1][1][:n]]), sep="\n")


{"news": news, "travel": travel, "end": end, "states": states, "logs": logs}[sys.argv[1]](*latest(sys.argv[2]), *map(int, sys.argv[3:]))
