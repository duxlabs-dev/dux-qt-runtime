from moves import *
APP = "files"
HOME = ("home", seq(K("esc", "alt+home"), S(700)))


def drop(name, a, b, early=None, late=None, esc=False, undo=K("esc", "ctrl+z"), **how):
    """One drag with what it leaves on the disk, then taken back, so that the next starts from the same. In one step: a folder opens under a drag that rests."""
    # At the start of a name: beside it a frame is drawn.
    a_how, b_how = {"dx": -60} | how.get("a_how", {}), {"dx": 0 if callable(b) else -60} | how.get("b_how", {})
    before, during = (early or "").split("+") if early else [], late.split("+") if late else []
    # A second dump while hovering can keep the drag here long enough to open the folder.
    yield f"{name} drop", seq(lambda w: w.hold(*before), carry(a, **a_how), O(b, steps=10, **b_how), S(120),
                              lambda w: w.hold(*during), *[lambda w: w.a.move(w.a.at[0] + 5, w.a.at[1], 4), S(80)] * bool(late), *[K("esc"), S(200)] * esc,
                              R, S(150), lambda w: w.let(*before, *during), S(900))
    if early == "alt":
        yield f"{name} choose", seq(C("Link"), S(900))
    yield f"{name} undo", seq(undo, S(900))


def row(a, b, **how):
    """The same drag with every way to hold the modifiers."""
    ways = {"plain": {}, "shift": {"late": "shift"}, "ctrl": {"late": "ctrl"}, "both": {"late": "ctrl+shift"}, "alt": {"early": "alt"}, "alt late": {"late": "alt"}, "shift first": {"early": "shift"}, "ctrl first": {"early": "ctrl"},
            "esc": {"esc": True}, "ctrl esc": {"late": "ctrl", "esc": True}}
    return [step for name, way in ways.items() for step in drop(name, a, b, **way, **how)]


SELECTED = [("two", seq(C("alpha.txt"), held("ctrl", C("gamma.md")), S(200)))]
FOLDER = [HOME, ("opens under it", seq(carry("beta.txt", dx=-60), O("Documents", steps=10), S(1800))), ("opened drop", seq(R, S(900))), ("opened undo", seq(K("ctrl+z"), S(900))), ("back home", seq(C("Home"), S(700))), *row("beta.txt", "Documents"), *SELECTED, *drop("selection", "gamma.md", "Downloads"), *drop("tree", "Pictures", "Documents"), *drop("itself", "Documents", "Documents"), *drop("on a file", "beta.txt", "alpha.txt"),
          ("clash", seq(C("beta.txt"), K("ctrl+c"), C("Downloads", times=2), S(600), K("ctrl+v"), S(900), K("alt+up"), S(600))), *drop("same name", "beta.txt", "Downloads")]
PLACE = lambda name: lambda i: i.get("text") == name and i["box"][0] < 200
SIDEBAR = [("documents", seq(C("Documents", times=2), S(700))), *row("report.txt", PLACE("Home")), *drop("to trash", "report.txt", PLACE("Trash")), *drop("folder to trash", "inner", PLACE("Trash")), *drop("trash ctrl", "notes.md", PLACE("Trash"), late="ctrl"), *drop("trash esc", "notes.md", PLACE("Trash"), esc=True), *drop("to recent", "notes.md", PLACE("Recent")),
           ("rest on home", seq(carry("notes.md", PLACE("Home")), S(1500))), ("rest let", seq(R, S(900)))]
def slowly(mod): return [(f"slow {mod}", seq(carry("beta.txt", dx=-60), O("plain.txt", steps=10), S(300), lambda w: w.hold(*mod.split("+")), S(300), O("plain.txt", dx=9), S(500))), (f"slow {mod} drop", seq(R, S(200), lambda w: w.let(*mod.split("+")), S(900))), (f"slow {mod} undo", seq(K("esc", "ctrl+z"), S(900)))]
PANES = [("split", seq(K("f3"), S(800))), ("right", seq(C("Documents", nth=-1, times=2), S(700))), *row("beta.txt", "plain.txt"), *drop("into folder", "beta.txt", "inner"), *drop("folder over", "Pictures", "table.csv"),
         *drop("back", "report.txt", "gamma.md"), *drop("back ctrl", "report.txt", "Downloads", late="ctrl"), *drop("same pane", "report.txt", "table.csv"), *slowly("ctrl"), *slowly("shift"), *slowly("ctrl+shift"), ("slow esc", seq(carry("beta.txt", dx=-60), O("plain.txt", steps=10), S(400), K("esc"), S(400), O("plain.txt", dx=9), S(300))), ("slow esc drop", seq(R, S(900))), ("one again", seq(K("f3"), S(600)))]


def place(title, x, y): return lambda w: w.a.sway_msg(0, f'[title="^{title}"] move absolute position {x} {y}')


def take_back(w):
    try: w.click("Undo")
    except IndexError:
        there = next(d for d in w.a.dump() if d["title"] == "Documents")
        w.a.move(*w.point(there, 330, 612), 4), w.click(None), w.keys("esc", "ctrl+z")


LEFT, RIGHT = {"title": "Home"}, {"title": "Documents"}
THERE = {"a_how": LEFT, "b_how": RIGHT, "undo": take_back}
WINDOWS = [("second", seq(place("Home", 0, 200), S(300), K("ctrl+n"), S(1500))), ("apart", seq(place("Home", 960, 200), S(400))), ("go in", seq(lambda w: (w.a.move(1290, 385, 4), w.click(None, times=2)), S(900))),
           ("left back", seq(place("Home", 0, 200), S(500))), *row("beta.txt", "plain.txt", **THERE), *drop("into folder", "beta.txt", "inner", **THERE), *drop("to its sidebar", "beta.txt", PLACE("Trash"), **THERE),
           *drop("from there", "report.txt", "Downloads", a_how=RIGHT, b_how=LEFT, undo=take_back), *drop("beside both", "beta.txt", (0, -150), a_how=LEFT)]
PARTS = {"folder": FOLDER, "sidebar": SIDEBAR, "panes": PANES, "windows": WINDOWS}
