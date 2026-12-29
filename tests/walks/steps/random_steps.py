"""Steps from a seed, made before the walk starts. What they hit is chosen by a fraction among what is visible, so both runtimes hit the same as long as they show the same."""
import random
from moves import *

# Ends the program or only leads out of it.
AVOID = {"close", "Quit", "Close window", "Close", "power_settings_new", "logout"}


def visible(w, kind=("text", "field")):
    found = []
    for win in w.a.dump():
        for i in win["items"]:
            x, y, wd, h = i["box"]
            inside = 0 <= x + wd / 2 < win["size"][0] and 0 <= y + h / 2 < win["size"][1]
            if i["kind"] in kind and inside and wd > 0 and h > 0 and str(i.get("text", "")) not in AVOID and i.get("opacity", 1) != 0:
                found.append((win["where"], round(y), round(x), win, i))
    # An open menu lies above the window that takes the keyboard. Only ours calls one active.
    front = [f for f in found if f[0].startswith(("DContextMenu", "DDropdown"))] or [f for f in found if f[3]["active"]]
    return sorted(front or found, key=lambda f: f[:3])


def spot(w, part):
    found = visible(w)
    *_, win, i = found[int(part * len(found))]
    x, y, wd, h = i["box"]
    return w.point(win, x + wd / 2, y + h / 2)


def to(w, part, steps=4):
    w.a.move(*spot(w, part), steps)
    w.say("sleep 40")


def press_on(part, button="left", times=1): return lambda w: (to(w, part), w.click(None, button=button, times=times))
def rest_on(part): return lambda w: to(w, part)
def turn_on(part, *notches): return lambda w: (to(w, part), [(w.say(f"wheel {n}"), w.say("sleep 90")) for n in notches])


def pull(a, b, drop):
    def go(w):
        to(w, a)
        end = spot(w, b)
        w.press(), w.say("sleep 60"), w.a.move(*end, 12), w.say("sleep 250")
        if not drop:
            w.keys("esc")
        w.release()
    return go


class Seeds(dict):
    """A part for every seed, with `count` random steps."""
    def __init__(self, keys, words, begin=(), count=60):
        self.keys_, self.words, self.begin, self.count = keys, words, list(begin), count

    def __missing__(self, seed):
        r = random.Random(int(seed))
        steps = list(self.begin)
        for i in range(self.count):
            a, b = r.random(), r.random()
            kind = r.choices(["click", "right", "double", "rest", "wheel", "drag", "type", "key", "esc"], [26, 6, 6, 5, 8, 9, 10, 22, 8])[0]
            if kind == "click": do, what = press_on(a), f"{a:.3f}"
            elif kind == "right": do, what = press_on(a, "right"), f"{a:.3f}"
            elif kind == "double": do, what = press_on(a, times=2), f"{a:.3f}"
            elif kind == "rest": do, what = rest_on(a), f"{a:.3f}"
            elif kind == "wheel":
                n = r.choice([1, 1, 2, 3, -1, -2])
                do, what = turn_on(a, *[n // abs(n)] * abs(n)), f"{a:.3f} {n}"
            elif kind == "drag":
                drop = r.random() < 0.8
                do, what = pull(a, b, drop), f"{a:.3f} {b:.3f}{'' if drop else ' esc'}"
            elif kind == "type":
                word = r.choice(self.words)
                do, what = T(word), word
            elif kind == "key":
                keys = [r.choice(self.keys_)] * r.choice([1, 1, 1, 2, 4])
                do, what = K(*keys), " ".join(keys)
            else: do, what = K("esc"), ""
            steps += [(f"{kind} {what}".strip(), seq(do, S(350)))]
        return steps + [("esc 1", K("esc")), ("esc 2", K("esc")), ("end", S(2500))]
