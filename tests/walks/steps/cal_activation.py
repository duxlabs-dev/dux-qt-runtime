"""The event window loses activation with its parent when the desktop takes focus."""
from moves import C, S

APP = "calendar"


def desktop(w):
    w.a.move(45, 50, 5)
    w.click(None)
    windows = w.a.settle()
    if len(windows) != 2 or any(win["active"] for win in windows):
        raise AssertionError("Expected two inactive windows after the desktop click")


# The first event can be under the month cell's overflow button.
def today(item):
    return item.get("text", "").startswith(("Home today ", "Work today "))


PARTS = {"event": [("ready", S(1300)), ("event", C(today)), ("wait", S(800)),
                   ("parent", C((100, 25))), ("desktop", desktop)]}
