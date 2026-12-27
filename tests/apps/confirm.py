"""Triage a sweep with an independently captured, slower replay of its steps."""

import csv
import sys
from collections import Counter
from pathlib import Path

from compare import compare, cv


def results(folder):
    with (folder / "pairs.csv").open() as f:
        return {(r["group"], r["step"]): r for r in csv.DictReader(f)}


def classify(old, new, regions):
    if min(int(r["area"]) for r in (old, new)) < 0:
        return "missing"
    notes = [r[side + " observation"] for r in (old, new) for side in ("Qt", "Rune")]
    if any("ERROR" in n or "UNSETTLED" in n for n in notes):
        return "unsettled"
    if any(
        "FAILED" in n
        or "NOT_FOUND" in n
        or "NOT_AVAILABLE" in n
        or "NOT_SUPPORTED" in n
        for n in notes
    ):
        return "unavailable"
    if all("like startup" in n for n in notes):
        return "startup-like"
    if regions:
        return "repeatable"
    if int(old["area"]) == int(new["area"]) == 0:
        return "close"
    if int(new["area"]) == 0:
        return "cleared"
    if int(old["area"]) == 0:
        return "replay only"
    return "variable"


def confirm(first, second):
    initial, retry = map(results, (first, second))
    if initial.keys() != retry.keys():
        raise ValueError("Need both runs of each step")
    counts = Counter()
    rows = []
    with (second / "stable-regions.csv").open("w") as f:
        writer = csv.writer(f, lineterminator="\n")
        writer.writerow(["group", "step", "area", "candidate", "x y width height"])
        for (group, tag), old in initial.items():
            new = retry[group, tag]
            regions = []
            if min(int(old["area"]), int(new["area"])) > 0:

                def images(folder, g=group, t=tag):
                    return [
                        cv.imread(str(folder / g / side / (t + ".png")))
                        for side in ("qt", "rune")
                    ]

                regions = compare(*images(second), prior=images(first))
                for item in regions:
                    writer.writerow([group, tag, *item])
            status = classify(old, new, regions)
            counts[status] += 1
            rows.append(
                [
                    group,
                    tag,
                    status,
                    old["area"],
                    new["area"],
                    sum(x[0] for x in regions),
                    regions[0][2] if regions else "",
                ]
            )
    with (second / "confirmed.csv").open("w") as f:
        writer = csv.writer(f, lineterminator="\n")
        writer.writerow(
            [
                "group",
                "step",
                "status",
                "first",
                "retry",
                "stable",
                "largest x y width height",
            ]
        )
        writer.writerows(sorted(rows, key=lambda row: -row[5]))
    print(dict(counts))


if __name__ == "__main__":
    confirm(Path(sys.argv[1]), Path(sys.argv[2]))
