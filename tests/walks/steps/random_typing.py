"""Seeded editing of one text field: keys, dead keys, another script, an input method, the mouse and the clipboard."""
import random
from moves import *

WORDS = ["one", "two-three", "a", "it's", "x_y z", " ", "  ", "4.5", "Kase", "end."]
HEBREW = ["akuo", "gk", "a", "t c"]
DEAD = ["'e", "`a", '"u', "^o", "~n", "' ", "''", "'x", "'1", '"']
COMPOSED = ["に", "にほ", "日本", "é", "👍🏽", "한"]
OUTSIDE = ["pasted", "שלום world", "a👨‍👩‍👧b", "e\u0301x", "two\nlines", "tab\there", "مرحبا"]
MOVES = "left right home end ctrl+left ctrl+right left right".split()
HOLDING = [f"shift+{m}" for m in MOVES if "+" not in m] + ["ctrl+shift+left", "ctrl+shift+right", "ctrl+a"]
ERASING = ["backspace", "delete", "ctrl+backspace", "ctrl+delete"]
LINES = ["up", "down", "ctrl+home", "ctrl+end", "shift+up", "shift+down", "enter", "pgup", "pgdown"]


def layout(n, text): return lambda w: (w.say(f"layout {n}"), w.type(text), w.say("layout 0"))


def compose(*parts, last):
    """An input method shows what it has so far, then puts `last` in its place."""
    def go(w):
        w.say("im on"), w.say("sleep 60")
        for p in parts:
            w.say(f"preedit {len(p.encode())} {p}"), w.say("sleep 60")
        w.say(f"commit {last}" if last else "preedit 0 "), w.say("sleep 60"), w.say("im off")
    return go


def spot(w, x, y):
    win, box = next((d, d["focus"]["box"]) for d in w.a.dump() if d["focus"] and d["focus"].get("text") is not None)
    return w.point(win, box[0] + min(box[2] - 2, x * 160), box[1] + (box[3] / 2 if box[3] < 60 else y * min(box[3], 90)))


def pointing(a, b=None, times=1, button="left", shift=False):
    def go(w):
        w.say("sleep 450")
        if shift: w.hold("shift")
        w.a.move(*spot(w, *a), 3), w.say("sleep 30")
        if b:
            w.press(), w.a.move(*spot(w, *b), 6), w.release()
        else:
            w.click(None, button=button, times=times)
        if shift: w.let("shift")
    return go


class Typing(dict):
    """Parts `field-seed`. `fields` gives the steps that lead into one, and whether it has lines."""
    def __init__(self, fields, count=45):
        self.fields, self.count = fields, count

    def __missing__(self, part):
        name, seed = part.rsplit("-", 1)
        begin, lines = self.fields[name]
        r, steps = random.Random(part), [("into", begin), ("first", T("some words here"))]
        spot = lambda: (r.random(), r.random())
        kinds = {"type": 8, "move": 9, "hold": 8, "erase": 6, "undo": 5, "redo": 3, "copy": 3, "cut": 2, "paste": 4, "outside": 4, "hebrew": 4, "dead": 5, "compose": 5, "cancel": 2,
                 "click": 4, "double": 2, "triple": 1, "drag": 4, "shift click": 2, "middle": 1, "lines": 6 if lines else 0}
        for _ in range(self.count):
            kind = r.choices(list(kinds), kinds.values())[0]
            match kind:
                case "type": what = r.choice(WORDS); do = T(what)
                case "move": what = " ".join([r.choice(MOVES)] * r.choice([1, 1, 2, 4])); do = K(*what.split())
                case "hold": what = " ".join([r.choice(HOLDING)] * r.choice([1, 2, 3])); do = K(*what.split())
                case "erase": what = r.choice(ERASING); do = K(what)
                case "lines": what = r.choice(LINES); do = K(what)
                case "undo": what = "ctrl+z"; do = K(*[what] * r.choice([1, 1, 2, 3]))
                case "redo": what = "ctrl+shift+z"; do = K(*[what] * r.choice([1, 2]))
                case "copy" | "cut" | "paste": what = {"copy": "ctrl+c", "cut": "ctrl+x", "paste": "ctrl+v"}[kind]; do = seq(K(what), S(80))
                case "outside": what = r.choice(OUTSIDE); do = seq(copied(what), S(120), K("ctrl+v"), S(80))
                case "hebrew": what = r.choice(HEBREW); do = layout(2, what)
                case "dead": what = r.choice(DEAD); do = layout(1, what)
                case "compose": what = r.choice(COMPOSED); do = compose(what[:1], what, last=what)
                case "cancel": what = r.choice(COMPOSED); do = compose(what, last="")
                case "click": what = spot(); do = pointing(what)
                case "double": what = spot(); do = pointing(what, times=2)
                case "triple": what = spot(); do = pointing(what, times=3)
                case "drag": what = (spot(), spot()); do = pointing(*what)
                case "shift click": what = spot(); do = pointing(what, shift=True)
                case "middle": what = spot(); do = pointing(what, button="middle")
            steps.append((f"{kind} {what!r}", do))
        return steps
