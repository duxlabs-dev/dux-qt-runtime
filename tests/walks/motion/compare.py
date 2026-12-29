# SPDX-License-Identifier: LGPL-3.0-only
"""Measure progress against the two pictures in this run, in compositor time."""
import json
from pathlib import Path
import re

from PIL import Image, ImageChops, ImageStat

# At quarter resolution. Stay clear of clocks, frame shadows and the pointer.
BOX = {
    "launcher": (165, 75, 315, 225),
    "control": (336, 12, 480, 165),
    "notice": (353, 10, 479, 66),
    "clear": (353, 10, 479, 66),
    "osd": (222, 255, 258, 284),
    "magnify": (209, 250, 271, 299),
    "unlock": (0, 15, 480, 287),
    "folder": (184, 96, 292, 205),
    "swipe": (170, 72, 366, 226),
}


def distance(a, b):
    return sum(ImageStat.Stat(ImageChops.difference(a, b)).mean) / 3


def shape(curve, start, end):
    return [[p for t, p, *_ in curve if t <= start + (end - start) * i / 9][-1] for i in range(10)]


def shapes(actual):
    """Where a refresh falls decides which picture first passes 8%, so allow for one either way."""
    curve = actual["curve"]
    first = [t for t, *_ in curve].index(actual["start"])
    for t, *_ in curve[max(first - 1, 0):first + 2]:
        if t < actual["start"] + actual["duration"]:
            yield shape(curve, t, actual["start"] + actual["duration"])


def measure(frames):
    a, b = frames[0][1], frames[-1][1]
    span = distance(a, b)
    if span < .1:
        raise ValueError(f"unchanged ({span:.2f})")
    curve = []
    for t, frame in frames:
        da, db = distance(frame, a), distance(frame, b)
        # For each channel a convex mix costs exactly |b-a| via the intermediate
        # picture. The excess counts pixels outside their endpoint interval.
        curve.append((round(t), (span + da - db) / (2 * span), (da + db - span) / (2 * span)))
    start = next(t for t, p, _ in curve if p >= .08)
    end = next(t for t, p, _ in curve if p >= .92)
    samples = shape(curve, start, end)
    peak = back = 0
    for _, p, _ in curve:
        back = max(back, peak - p)
        peak = max(peak, p)
    return dict(span=round(span, 2), start=start, duration=end - start,
                outside=round(max(e for _, _, e in curve), 3), reversal=round(back, 3),
                samples=[round(x, 2) for x in samples], curve=curve)


def observations(app):
    with app.fixture_file(app.dir / "frames", "r") as f:
        timeline = [(int(i), float(t)) for i, t in (line.split() for line in f)]
    for (name, start), stop in zip(app.events.items(), list(app.events.values())[1:]):
        box = BOX[name.split("-")[0]]
        if name == "osd":
            stop = start + 2850
        if name in ("clear", "magnify"):
            stop = start + 1450
        frames = []
        for i, t in timeline:
            if start - 100 <= t < stop:
                with app.fixture_file(app.dir / "movie" / f"{i}.jpg", "rb") as f:
                    frames.append((t - start, Image.open(f).convert("RGB").crop(box)))
        if name == "osd":
            yield "osd-in", [(t, im) for t, im in frames if t < 1150]
            yield "osd-out", [(t, im) for t, im in frames if t >= 1150]
        else:
            yield name, frames


def check(name, actual, qt):
    if actual["start"] > qt["start"] + (1500 if name.endswith("-in") else 950):
        yield "late first change"
    if actual["duration"] > 3 * qt["duration"] + 350:
        yield "stretched transition"
    if name == "osd-out" and actual["start"] < qt["start"] - 500:
        yield "short OSD hold"
    if not .25 * qt["span"] <= actual["span"] <= 3 * qt["span"]:
        yield "unexpected endpoints"
    if actual["reversal"] > qt["reversal"] + .18:
        yield "earlier picture returned"
    if actual["outside"] > qt["outside"] + .22:
        yield "picture outside endpoint mix"
    # A single refresh can cover the entire 8–92% interval. Compare the
    # shape only where the compositor actually sampled intermediate frames.
    if actual["duration"] and qt["duration"]:
        error = min(sum(abs(a - b) for a, b in zip(s, qt["samples"])) / 10 for s in shapes(actual))
        if error > .36:
            yield f"curve error {error:.2f}"


def curtain(lines):
    # A compositor may coalesce both commits into one refresh. Check the
    # protocol order too. A shell timeout can skip the curtain altogether.
    surface = None
    attached = committed = released = False
    for line in lines:
        if "get_layer_surface(" in line and '"dms:lock-curtain"' in line:
            surface = re.search(r"wl_surface[@#]\d+", line)[0]
        if surface and not attached and surface + ".attach(wl_buffer" in line:
            if released:
                yield "curtain arrived after unlock"
                return
            attached = True
        if surface and attached and surface + ".commit()" in line:
            committed = True
        if "unlock_and_destroy()" in line:
            if attached and not committed:
                yield "uncommitted curtain at unlock"
            released = True
        if surface and surface + ".destroy()" in line:
            surface = None
    if not released:
        yield "missing session unlock"


def compare(app):
    qt = json.loads(Path(__file__).with_name("qt.json").read_text())
    failures = []
    results = {}
    for name, frames in observations(app):
        if (len(frames) < 3 or frames[-1][0] - frames[0][0] < 650
                or name != "osd-out" and frames[0][0] > 0):
            failures.append(f"{name} incomplete film")
            continue
        try:
            result = measure(frames)
        except ValueError as error:
            failures.append(f"{name} {error}")
            continue
        print(name, {k: v for k, v in result.items() if k != "curve"})
        results[name] = result
        failures.extend(f"{name} {issue}" for issue in check(name, result, qt[name]))
    if app.name == "shell":
        with app.fixture_file(app.run / "program.log", "rb") as f:
            failures.extend(curtain(line.decode(errors="replace") for line in f))
    with app.fixture_file(app.dir / "motion.json", "w") as f:
        json.dump(results, f)
    if failures:
        raise RuntimeError(f"{app.dir} " + ", ".join(failures))
