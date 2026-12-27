"""Find unmatched regions after suppressing small differences in rasterization."""

import csv
import os
import re
import sys
from collections import Counter, defaultdict
from functools import lru_cache
from pathlib import Path

os.environ["OPENBLAS_NUM_THREADS"] = "1"
import cv2 as cv
import numpy as np

from cases import load

cv.setNumThreads(1)


def compare(a, b, prior=None):
    # Allocate an interval of acceptable colours in a one-pixel neighbourhood
    # after low-pass filtering at half resolution. Check both directions.
    def smooth(img):
        return cv.GaussianBlur(
            cv.resize(img, None, fx=0.5, fy=0.5, interpolation=cv.INTER_AREA),
            (3, 3),
            0.65,
        )

    a, b = map(smooth, (a, b))

    def error(x, y):
        return cv.max(
            cv.subtract(x, cv.dilate(y, None)), cv.subtract(cv.erode(y, None), x)
        )

    delta = cv.max(error(a, b), error(b, a)).max(axis=2)
    if prior is not None:
        # A difference must survive the second run in the same place. If a
        # runtime disagrees with itself there, leave this region for review.
        old_a, old_b = map(smooth, prior)
        old_delta = cv.max(error(old_a, old_b), error(old_b, old_a)).max(axis=2)
        noise = cv.max(cv.absdiff(a, old_a), cv.absdiff(b, old_b)).max(axis=2)
        delta = cv.subtract(cv.min(delta, old_delta), noise)
    mask = np.uint8(delta > 18)
    _, _, stats, _ = cv.connectedComponentsWithStats(
        cv.dilate(mask, np.ones((7, 10), np.uint8))
    )
    regions = []
    for x, y, w, h, _ in stats[1:]:
        sl = np.s_[y : y + h, x : x + w]
        area = int(mask[sl].sum()) * 4
        if area < 72:
            continue
        xm, ym = max(0, x + 4), max(0, y + 3)
        rect = (2 * xm, 2 * ym, max(2, 2 * w - 18), max(2, 2 * h - 12))
        ea, eb = (int(cv.Canny(im[sl], 45, 95).sum() // 255) for im in (a, b))
        kind = (
            "less detail"
            if ea > 1.8 * eb + 8
            else "more detail"
            if eb > 1.8 * ea + 8
            else "colour"
            if area > w * h * 1.7
            else "geometry"
        )
        regions.append((area, kind, " ".join(map(str, rect))))
    return sorted(regions, reverse=True)


@lru_cache(maxsize=400)
def thumbnail(path):
    img = cv.imread(str(path), cv.IMREAD_REDUCED_COLOR_8)
    return img[6:-7] if img is not None else None


def changes(path):
    # Separate IPC success from the question of whether it displayed anything.
    notes = defaultdict(list)
    for log in sorted(path.glob("*.log")):
        start = path / ("_start" + log.stem + ".png")
        prev = start
        tag = "startup"
        for line in log.read_text(errors="replace").splitlines():
            if line.startswith("@@ "):
                if line.startswith(("@@ ERROR", "@@ UNSETTLED")):
                    notes[tag].append(line.split()[1])
                    continue
                tag = line[3:]
                current = path / (tag + ".png")
                if not current.exists():
                    continue
                targets = [(start, "startup"), (prev, "previous")]
                if path.parent.name == "bottom":
                    targets.append(
                        (
                            path.parents[1] / "pages" / path.name / (tag[2:] + ".png"),
                            "top",
                        )
                    )
                for ref, kind in targets:
                    if (
                        ref.exists()
                        and thumbnail(current).shape == thumbnail(ref).shape
                        and np.count_nonzero(
                            np.max(
                                cv.absdiff(thumbnail(current), thumbnail(ref)), axis=2
                            )
                            > 18
                        )
                        < 18
                    ):
                        notes[tag].append("like " + kind)
                prev = current
            elif re.match(
                r"^[A-Z_]+(_FAILED|_NOT_FOUND|_NOT_AVAILABLE|_NOT_SUPPORTED)|^ERROR:|^Error: GDBus",
                line,
            ):
                notes[tag].append(
                    "SERVICE_NOT_AVAILABLE"
                    if "not available" in line.lower()
                    else line.split(":")[0]
                )
    return notes


def warnings(path):
    groups = defaultdict(Counter)
    for f in sorted(path.glob("*.log")):
        label = "startup"
        for raw in f.read_text(errors="replace").splitlines():
            s = re.sub(r"\x1b\[[0-9;]*m", "", raw).strip()
            if s.startswith("@@ "):
                if not s.startswith(("@@ ERROR", "@@ UNSETTLED")):
                    label = s[3:]
                    continue
            elif not re.match(
                r".*(?:GLib|Gtk)-.*(?:WARNING|ERROR|CRITICAL)|(?:WARN|WARNING|ERROR|FATAL|Error)\b|(?:Type|Reference|Syntax)Error|thread .* panicked",
                s,
            ):
                continue
            s = re.sub(r'/tmp/(?:qa|dux-bench)-[^/\s"\']+', "<home>", s)
            s = re.sub(
                r"0x[0-9a-fA-F]+|\b(?:id|pid)=\d+|[a-f0-9]{24,}|\b\d{11,}\b", "<id>", s
            )
            s = re.sub(r"^(WARN|ERROR)(?: scene| qml)?:?\s+", r"\1 ", s)
            s = re.sub(r"^\(dfiles:\d+\)", "(dfiles)", s)
            s = re.sub(r"/home/[^/]+/", "<root>/", s)
            s = re.sub(r"\bpid[=: ]+\d+|:1\.\d+\b", "<pid>", s)
            groups[s][label] += 1
    return groups


def report(out, groups):
    rows = []
    diffs = []
    issues = []
    for path in sorted(out.iterdir()):
        if not path.is_dir() or (groups and path.name not in groups):
            continue
        qt, rune = path / "qt", path / "rune"
        q, r = warnings(qt), warnings(rune)
        notes = [changes(qt), changes(rune)]
        for msg in sorted(q.keys() | r.keys()):
            if q[msg] == r[msg]:
                continue
            issues.append(
                [
                    path.name,
                    sum(q[msg].values()),
                    sum(r[msg].values()),
                    msg,
                    " ".join(q[msg]),
                    " ".join(r[msg]),
                ]
            )
        selection = path / "selected.txt"
        steps = selection.read_text().splitlines() if selection.exists() else load(path.name)
        names = {
            step.split("\t")[0] + ".png"
            for step in steps
            if step and not step.startswith("#")
        }
        for n in sorted(names):
            imgs = [
                cv.imread(str(d / n)) if (d / n).exists() else None for d in (qt, rune)
            ]
            if any(im is None for im in imgs):
                rows.append([path.name, n[:-4], -1, "capture missing", "", "", ""])
                continue
            if imgs[0].shape != imgs[1].shape:
                rows.append([path.name, n[:-4], -1, "output geometry", "", "", ""])
                continue
            regions = compare(*imgs)
            for item in regions:
                diffs.append([path.name, n[:-4], *item])
            rows.append(
                [
                    path.name,
                    n[:-4],
                    sum(area for area, *_ in regions),
                    *(regions[0][1:] if regions else ("close", "")),
                    *[" ".join(side[n[:-4]]) for side in notes],
                ]
            )
    if not rows:
        raise ValueError("No test inputs found")
    for name, header, items in [
        (
            "warnings",
            ["group", "Qt", "Rune", "message", "Qt steps", "Rune steps"],
            issues,
        ),
        ("regions", ["group", "step", "area", "candidate", "x y width height"], diffs),
        (
            "pairs",
            [
                "group",
                "step",
                "area",
                "candidate",
                "x y width height",
                "Qt observation",
                "Rune observation",
            ],
            sorted(rows, key=lambda row: -row[2]),
        ),
    ]:
        with (out / (name + ".csv")).open("w") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(header)
            w.writerows(items)
    print(
        len(rows),
        "pairs including",
        sum(r[3] == "capture missing" for r in rows),
        "missing,",
        sum(r[3] == "output geometry" for r in rows),
        "different output sizes,",
        sum(r[2] == 0 for r in rows),
        "close,",
        len(issues),
        "warning deltas",
    )


if __name__ == "__main__":
    report(Path(sys.argv[1]), sys.argv[2:])
