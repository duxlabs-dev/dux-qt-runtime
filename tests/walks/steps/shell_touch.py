from random_touch import Fingers, S
from shell_lib import ipc
APP, TOUCH = "shell", True
OPENS = [("settings", "open"), ("spotlight", "open"), ("control-center", "open"), ("dash", "open", "overview"), ("dash", "open", "wallpaper"), ("notepad", "open"), ("notifications", "open"), ("settings", "openWith", "motion")]


def again(r):
    words = r.choice(OPENS)
    return " ".join(words), lambda w: (ipc(*words)(w), w.say("sleep 900"))


PARTS = Fingers([("wait", S(2500))], again)
