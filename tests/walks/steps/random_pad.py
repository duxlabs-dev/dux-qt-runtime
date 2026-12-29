"""Seeded two-finger scrolling on a trackpad, over lists and over anything else. They aim as random_steps.py does."""
import random
from moves import *
from random_steps import visible

AXES = {"down": (0, 1), "up": (0, -1), "right": (1, 0), "left": (-1, 0), "aslant": (0.6, 1), "nearly down": (0.15, 1)}
TICK = 8


def spot(w, part):
    """Over a list that has something to scroll, if there is one."""
    lists = [f for f in visible(w, ("flick",)) if any(size > side + 1 for size, side in zip(f[4]["size"], f[4]["box"][2:]))]
    found = lists or visible(w)
    *_, win, i = found[int(part * len(found))]
    x, y, wd, h = i["box"]
    sx, sy = win["size"]
    middle = lambda at, long, side: (max(at, 0) + min(at + long, side)) / 2
    return w.point(win, middle(x, wd, sx), middle(y, h, sy))


def push(w, way, speeds, lift=True):
    dx, dy = AXES[way]
    for v in speeds: w.say(f"finger {round(dx * v, 2)} {round(dy * v, 2)}"), w.say(f"sleep {TICK}")
    if lift: w.say("lift")


def flick(top, n=10): return [top * min(1, (i + 1) / 4) for i in range(n)]
OTHER = {"down": "up", "up": "down", "left": "right", "right": "left", "aslant": "up", "nearly down": "up"}


def scroll(kind, at, way, top):
    def go(w):
        w.a.move(*spot(w, at), 4), w.say("sleep 60")
        match kind:
            case "slow": push(w, way, [1.5] * 50)
            case "flick": push(w, way, flick(top))
            case "rest": push(w, way, flick(top), lift=False), w.say("sleep 150"), w.say("lift")
            case "turn": push(w, way, flick(top, 14), lift=False), push(w, OTHER[way], flick(top, 8))
            case "again": push(w, way, flick(top)), w.say("sleep 120"), push(w, way, flick(top)), w.say("sleep 120"), push(w, way, flick(top))
            case "against": push(w, way, flick(top)), w.say("sleep 200"), push(w, OTHER[way], flick(top / 2))
            case "catch": push(w, way, flick(top)), w.say("sleep 200"), push(w, way, [0.5] * 3)
            case "ctrl": w.hold("ctrl"), push(w, way, [3] * 25), w.let("ctrl")
    return go


class Pad(dict):
    """A part for every number. `again` gives a step that opens something else, for every eighth."""
    def __init__(self, begin=(), again=None, count=45):
        self.begin, self.again, self.count = list(begin), again, count

    def __missing__(self, seed):
        r = random.Random(f"pad {seed}")
        steps = list(self.begin)
        for i in range(self.count):
            if self.again and i % 8 == 0: steps.append(self.again(r))
            kind = r.choices(["slow", "flick", "rest", "turn", "again", "against", "catch", "ctrl"], [6, 10, 5, 6, 5, 5, 4, 2])[0]
            at, way, top = r.random(), r.choice(["down"] * 5 + ["up"] * 3 + ["right", "left", "aslant", "nearly down"]), r.choice([6, 12, 25, 40])
            steps.append((f"{kind} {at:.3f} {way} {top}", seq(scroll(kind, at, way, top), S(2200))))
        return steps + [("end", S(1500))]
