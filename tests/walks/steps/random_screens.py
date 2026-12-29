"""Two outputs of different scale. Windows go from one to the other by hand and by the compositor, which also changes the scale and unplugs one."""
import random
from moves import *
from random_steps import press_on, rest_on, pull, turn_on

SCREENS = ["mode 1800x1200@60Hz position 1920 0 scale 1.5"]
SECOND = "output HEADLESS-2 "


def sway(command, ms=900): return seq(lambda w: w.a.sway_msg(0, command), S(ms), lambda w: w.a.measure())


def send(x, y):
    """Puts the first window there, as the compositor's own keys would."""
    def go(w):
        n = w.a.windows()
        if n: w.a.sway_msg(0, f"[con_id={n[0]['id']}] move absolute position {x} {y}")
        w.say("sleep 700")
    return go


def tow(x, y, steps=30):
    """Takes the window by its title and brings its corner there."""
    def go(w):
        n = w.a.windows()
        if not n: return
        at = n[0]["rect"]
        w.a.move(at["x"] + at["width"] // 2, at["y"] + 14, 4), w.press(), w.say("sleep 60")
        w.a.move(x + at["width"] // 2, y + 14, steps), w.say("sleep 200"), w.release(), w.say("sleep 500")
    return go


# On the first, on both, on the second, over its far edge.
PLACES = [(300, 200), (1400, 100), (1700, 150), (1950, 60), (2100, 100), (2500, 200)]


class Screens(dict):
    """A part for every number. `again` gives a step that opens something else, for every eighth."""
    def __init__(self, keys, words, begin=(), again=None, count=50):
        self.keys_, self.words, self.begin, self.again, self.count = keys.split(), words, list(begin), again, count

    def __missing__(self, seed):
        r = random.Random(f"screens {seed}")
        steps, there = list(self.begin), True
        for i in range(self.count):
            if self.again and i % 8 == 0: steps.append(self.again(r))
            a, b, (x, y) = r.random(), r.random(), r.choice(PLACES)
            kind = r.choices(["send", "tow", "scale", "plug", "click", "right", "rest", "wheel", "drag", "type", "key", "esc"], [14, 10, 6, 5, 16, 14, 8, 6, 6, 4, 10, 8])[0]
            match kind:
                case "send": do, what = send(x, y), f"{x} {y}"
                case "tow": do, what = tow(x, y), f"{x} {y}"
                case "scale": what = r.choice(["1", "1.25", "1.5", "2"]); do = sway(f"{SECOND}scale {what}")
                case "plug": there = not there; what = "in" if there else "out"; do = sway(SECOND + ("enable" if there else "disable"), 1500)
                case "click": do, what = press_on(a), f"{a:.3f}"
                case "right": do, what = press_on(a, "right"), f"{a:.3f}"
                case "rest": do, what = seq(rest_on(a), S(900)), f"{a:.3f}"
                case "wheel": do, what = turn_on(a, 1, 1), f"{a:.3f}"
                case "drag": do, what = pull(a, b, True), f"{a:.3f} {b:.3f}"
                case "type": what = r.choice(self.words); do = T(what)
                case "key": what = r.choice(self.keys_); do = K(what)
                case "esc": do, what = K("esc"), ""
            steps.append((f"{kind} {what}".strip(), seq(do, S(400))))
        return steps + [("back", sway(SECOND + "enable")), ("esc 1", K("esc")), ("esc 2", K("esc")), ("end", S(2000))]
