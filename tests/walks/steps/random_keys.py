"""Seeded keyboard use without a mouse: Tab, arrows, Enter, Escape, menus, letters in lists and in fields, and the app's own keys."""
import random
from moves import *

ARROWS, FAR = ["up", "down", "left", "right"], ["home", "end", "pgup", "pgdown"]


def phrase(r, own, words):
    several = lambda keys, most: [r.choice(keys)] * r.randint(1, most)
    kind = r.choices(["tab", "arrows", "far", "select", "menu", "enter", "space", "word", "own", "esc"], [18, 18, 5, 5, 8, 8, 5, 8, 17, 8])[0]
    match kind:
        case "tab": return kind, several(["tab", "tab", "tab", "shift+tab"], 5)
        case "arrows": return kind, several(ARROWS, 4) + several(ARROWS, 2)
        case "far": return kind, several(FAR, 1)
        case "select": return kind, several(["shift+down", "shift+up", "shift+right", "shift+left", "shift+end", "shift+home", "ctrl+a"], 3)
        case "menu": return kind, [r.choice(["menu", "shift+f10"]), *several(["down", "down", "up"], 6), r.choice(["enter", "esc", "right", "left", "tab", "space"])]
        case "word": return kind, r.choice(words)
        case "own": return kind, several(own, 1)
        case "esc": return kind, several(["esc"], 2)
    return kind, [kind]


def on_close(w):
    """Whether the keyboard is on the button that would end the walk."""
    for win in w.a.dump():
        if win["active"] and win["focus"]:
            x, y, wd, h = win["focus"]["box"]
            if any(i.get("text") == "close" and y < 60 and x <= i["box"][0] <= x + wd and y <= i["box"][1] <= y + h for i in win["items"]): return True
    return False


def by_hand(what): return lambda w: w.keys(*(["esc"] if what in (["enter"], ["space"]) and on_close(w) else what))


class Hands(dict):
    """A part for every number. `again` gives a step that opens something else, for every eighth."""
    def __init__(self, own, words, begin=(), again=None, count=70):
        self.own, self.words, self.begin, self.again, self.count = own.split(), words, list(begin), again, count

    def __missing__(self, seed):
        r = random.Random(f"hands {seed}")
        steps = list(self.begin)
        for i in range(self.count):
            if self.again and i % 8 == 0: steps.append(self.again(r))
            kind, what = phrase(r, self.own, self.words)
            typed = isinstance(what, str)
            steps.append((f"{kind} {what if typed else ' '.join(what)}", seq(T(what) if typed else by_hand(what), S(450))))
        return steps + [("esc 1", K("esc")), ("esc 2", K("esc")), ("end", S(2500))]
