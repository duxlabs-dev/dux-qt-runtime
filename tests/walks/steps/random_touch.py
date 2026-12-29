"""Seeded fingers: taps, long presses, flicks, drags, two fingers. They aim as random_steps.py does."""
import random
from moves import *
from random_steps import spot

WAYS = {"up": (0, -1), "down": (0, 1), "left": (-1, 0), "right": (1, 0)}


def glide(w, starts, ends, ms, still=0):
    """Each finger from its start to its end, a place every 10 ms, then `still` ms at rest."""
    n = max(1, ms // 10)
    for k in range(1, n + 1):
        w.a.touch("move", *[(x + (u - x) * k / n, y + (v - y) * k / n) for (x, y), (u, v) in zip(starts, ends)])
        w.say("sleep 10")
    w.say(f"sleep {still}")


def tap(at, times=1, hold=40):
    def go(w):
        place = spot(w, at)
        for _ in range(times):
            w.a.touch("down", place), w.say(f"sleep {hold}"), w.a.lift(), w.say("sleep 70")
    return go


def slide(at, way, far, ms, before=0, still=0, back=False):
    def go(w):
        x, y = spot(w, at)
        end = x + WAYS[way][0] * far, y + WAYS[way][1] * far
        w.a.touch("down", (x, y)), w.say(f"sleep {before}")
        glide(w, [(x, y)], [end], ms, still)
        if back: glide(w, [end], [(x, y)], ms, still)
        w.a.lift()
    return go


def carry(a, b, before):
    def go(w):
        start, end = spot(w, a), spot(w, b)
        w.a.touch("down", start), w.say(f"sleep {before}")
        glide(w, [start], [end], 400, 200)
        w.a.lift()
    return go


def two(at, before, after, by=(0, 0)):
    """Two fingers side by side, `before` apart and `after` when they lift."""
    def go(w):
        x, y = spot(w, at)
        pair = lambda gap, dx=0, dy=0: [(x + dx - gap / 2, y + dy), (x + dx + gap / 2, y + dy)]
        w.a.touch("down", *pair(before)), w.say("sleep 30")
        glide(w, pair(before), pair(after, *by), 300, 60)
        w.a.lift(0, 1)
    return go


class Fingers(dict):
    """A part for every number."""
    def __init__(self, begin=(), again=None, count=45):
        self.begin, self.again, self.count = list(begin), again, count

    def __missing__(self, seed):
        r = random.Random(f"touch {seed}")
        steps = list(self.begin)
        for i in range(self.count):
            if self.again and i % 8 == 0: steps.append(self.again(r))
            a, b, way = r.random(), r.random(), r.choice(["up", "up", "down", "left", "right"])
            kind = r.choices(["tap", "twice", "long", "flick", "drag", "back", "hold drag", "carry", "pinch", "two", "esc"], [26, 5, 8, 16, 12, 4, 6, 6, 6, 4, 7])[0]
            what = f"{a:.3f}"
            match kind:
                case "tap": do = tap(a)
                case "twice": do = tap(a, 2)
                case "long": do = tap(a, hold=1000)
                case "flick": far = r.choice([80, 150, 300]); do = slide(a, way, far, r.choice([60, 100])); what += f" {way} {far}"
                case "drag": far = r.choice([6, 14, 40, 200]); do = slide(a, way, far, 350, still=250); what += f" {way} {far}"
                case "back": do = slide(a, way, 120, 200, still=100, back=True); what += f" {way}"
                case "hold drag": do = slide(a, way, 120, 300, before=1000, still=250); what += f" {way}"
                case "carry": do = carry(a, b, r.choice([60, 1000])); what += f" {b:.3f}"
                case "pinch": gaps = r.choice([(60, 240), (240, 60)]); do = two(a, *gaps); what += " {} {}".format(*gaps)
                case "two": do = two(a, 80, 80, (0, r.choice([-150, 150])))
                case "esc": do, what = K("esc"), ""
            steps.append((f"{kind} {what}".strip(), seq(do, S(700))))
        return steps + [("esc 1", K("esc")), ("esc 2", K("esc")), ("end", S(2500))]
