from moves import *
from shell_lib import go, ipc
APP = "shell"
M = ("wait", S(2500))
at = lambda x, y, **k: seq(go(x, y), lambda w: w.click(None, **k))
pull = lambda a, b, drop=True: seq(go(*a), P, S(60), go(*b, steps=12), S(200), *([R] if drop else []))
AWAY = at(300, 900)


def beside(text, dx, dy=0, to=0, **how):
    """The control right of a row's label, dragged by `to`."""
    def go(w):
        x, y = w.find(text, **how)
        w.a.move(x + dx, y + dy, 6), w.press(), w.say("sleep 60")
        if to:
            w.a.move(x + dx + to, y + dy, 12), w.say("sleep 150")
        w.release()
    return go


def notify(title, body="", *more):
    return lambda w: (w.a.client("notify-send", "-a", "Walk", *more, title, body), w.say("sleep 300"))


LAUNCHER = [
    M, ("open", ipc("spotlight", "open")), ("open wait", S(600)), *[(f"letter {c}", T(c)) for c in "maps"], ("typed", S(500)), ("erase", K("backspace", "backspace")), ("erased", S(400)), ("word", K("ctrl+backspace")), ("empty", S(400)), ("fast", T("text editor")), ("fast wait", S(500)), ("caret", K("left", "left", "left")), ("mid", T("x")), ("mid undo", K("ctrl+z")), ("home", K("home")), ("home type", T("a")), ("all", K("ctrl+a")), ("over", T("c")), ("over wait", S(500)),
    *each("down", "down", 4), *each("up", "up", 2), ("menu", K("menu")), ("menu wait", S(400)), ("menu down", K("down")), ("menu esc", K("esc")), ("row menu", K("shift+f10")), ("row wait", S(400)), ("row esc", K("esc")), ("paste", seq(copied("mail"), K("ctrl+a", "ctrl+v"))), ("paste wait", S(500)), ("calc", seq(K("ctrl+a"), T("12*(3+4)"))), ("calc wait", S(600)), ("calc enter", K("enter")), ("calc held", clipboard), ("closed", S(500)),
    ("open 2", ipc("spotlight", "toggle")), ("nothing", T("qqqq")), ("nothing wait", S(600)), ("nothing enter", K("enter")), ("nothing esc", K("esc", "esc")), ("closed 2", S(500)), ("modes", ipc("spotlight", "open")), ("mode 2", K("ctrl+2")), ("mode wait", S(500)), ("mode type", T("w")), ("mode 3", K("ctrl+3")), ("mode wait 2", S(500)), ("mode 1", K("ctrl+1")), ("tabs", K("ctrl+tab")), ("tabs wait", S(400)), ("click row", seq(K("ctrl+1", "ctrl+a"), T("music"), S(500), C("Music"))), ("started", S(700)),
]
NOTICES = [
    M, ("one", notify("First", "A short text")), ("shown", S(500)), ("hover", seq(go(1700, 110), S(300))), ("two", notify("Second", "With more text that has to wrap somewhere, since it is quite a lot longer than what fits into one line.")), ("three", notify("Third", "Has buttons", "-t", "20000", "--hint", "string:category:walk")), ("urgent", notify("Urgent", "Stays", "-u", "critical")), ("all shown", S(700)),
    ("swipe a bit", pull((1700, 110), (1740, 110))), ("swipe back", S(500)), ("swipe out", pull((1650, 110), (1900, 110))), ("swiped", S(700)), ("popup menu", at(1700, 110, button="right")), ("popup menu wait", S(400)), ("popup menu esc", K("esc")), ("popup click", at(1700, 110)), ("popup clicked", S(600)), ("clear popups", ipc("notifications", "dismissAllPopups")), ("cleared", S(600)),
    *[(f"more {i}", notify(f"Note {i}", f"Text {i}")) for i in range(5)], ("center", ipc("notifications", "open")), ("center wait", S(700)), *each("center down", "down", 3), ("center space", K("space")), ("center wait 2", S(500)), ("center e", K("e")), ("center up", K("up")), ("center delete", K("delete")), ("deleted", S(600)), ("center help", K("?")), ("center tab", K("tab")), ("center esc", K("esc", "esc")), ("center closed", S(600)),
    ("bell", at(1827, 23)), ("bell wait", S(700)), ("bell hover", seq(go(1650, 250), S(300))), ("bell expand", at(1650, 250)), ("bell expanded", S(600)), ("bell wheel", seq(SAY("wheel 1"), S(600))), ("bell menu", at(1650, 250, button="right")), ("bell menu wait", S(400)), ("bell menu esc", K("esc")), ("bell swipe", pull((1600, 250), (1850, 250))), ("bell swiped", S(700)), ("bell away", AWAY), ("bell closed", S(600)),
    ("quiet", ipc("notifications", "enableDoNotDisturbIndefinitely")), ("silent", notify("Silent", "Isn't shown")), ("silent wait", S(500)), ("loud", ipc("notifications", "disableDoNotDisturb")), ("clear", ipc("notifications", "clearAll")), ("clear wait", S(600)),
]
page = lambda name: [(name, ipc("settings", "openWith", name)), (f"{name} wait", S(900))]
SLIDERS = [
    M, *page("dock_appearance"), ("press", beside("Icon size", 450)), ("drag", beside("Icon size", 400, to=120)), ("drag back", beside("Icon size", 500, to=-300)), ("wheel on it", seq(O("Icon size", dx=450), SAY("wheel 1"), S(300))), ("keys", K("right", "right", "left")), ("ends", K("home")), ("page", K("pgup")), ("end", K("end")), ("tab", K("tab")), ("tab 2", K("tab")), ("next keys", K("right")), ("back tab", K("shift+tab")), ("esc during", seq(lambda w: beside("Spacing", 420, to=60)(w), K("esc"))), ("open again", S(700)),
    *page("motion"), ("motion tab", K("tab", "tab")), ("motion wheel", seq(go(1100, 700), SAY("wheel 2"), S(500))), ("motion low tab", K("tab", "tab")), *page("notifications"), ("entries", O("Position")), ("list open", C("Top Right")), ("list wait", S(400)), ("list down", K("down")), ("list enter", K("enter")), ("list closed", S(400)), ("wheel down", seq(go(1100, 700), SAY("wheel 5"), S(700))), ("wheel end", seq(SAY("wheel 40"), S(700))),
    *page("accessibility"), *each("tab in", "tab", 6), ("space", K("space")), ("space wait", S(500)), ("space back", K("space")),
]
TEXT = [
    M, *page("date_time"), ("into page", K("tab", "tab", "tab")), ("wheel", seq(go(1100, 700), SAY("wheel 3"), S(600))), *page("weather"), ("weather tabs", K("tab", "tab", "tab", "tab")), ("weather type", T("Paris")), ("weather esc", K("esc")), ("reopen", ipc("settings", "openWith", "lock_screen")), ("lock wait", S(900)), ("lock wheel", seq(go(1100, 700), SAY("wheel 4"), S(600))), ("field", C(lambda i: i["kind"] == "field", nth=-1)), ("typed", T("abc")), ("select", K("shift+left", "shift+left")), ("over", T("Z")), ("undo", K("ctrl+z")), ("word", K("ctrl+backspace")), ("enter", K("enter")),
    ("search", K("ctrl+f")), *[(f"find {c}", T(c)) for c in "dock"], ("find wait", S(800)), *each("find down", "down", 3), ("find up", K("up")), ("find enter", K("enter")), ("find open", S(1000)), ("find again", K("ctrl+f")), ("find all", K("ctrl+a")), ("find nothing", T("qqq")), ("nothing wait", S(700)), ("find esc", K("esc")), ("find esc 2", K("esc")), ("closed", S(500)),
]
CONTROL = [
    M, ("open", ipc("control-center", "open")), ("open wait", S(800)), *each("tab", "tab", 8), *each("back", "shift+tab", 2), ("down", K("down")), ("enter", K("enter")), ("enter wait", S(700)), ("esc", K("esc")), ("open again", S(600)), ("open 2", ipc("control-center", "open")), ("open 2 wait", S(800)),
    ("edit", C("dashboard_2_edit")), ("edit wait", S(700)), ("edit hover", go(1600, 200)), ("edit drag", pull((1600, 260), (1780, 260), drop=False)), ("edit over", go(1780, 330)), ("edit drop", R), ("edit dropped", S(700)), ("edit resize", pull((1660, 300), (1760, 300))), ("edit resized", S(500)), ("edit esc", K("esc")), ("edit left", S(600)),
    # Escape left edit mode with the control centre still open.
    ("slider", pull((1500, 88), (1560, 88))), ("tile", at(1500, 250)), ("tile wait", S(600)), ("tile again", at(1500, 250)), ("detail", at(1600, 125)), ("detail wait", S(700)), ("detail wheel", seq(SAY("wheel 1"), S(400))), ("dark", C("Night mode")), ("dark wait", S(700)), ("outside", AWAY), ("closed", S(600)),
]
TOUR = [M] + [s for name in ("theme", "wallpaper_folders", "theme_fonts", "theme_surfaces", "dankbar_settings", "dankbar_widgets", "dock_widgets", "launcher", "desktop_widgets", "osd", "wellbeing", "audio", "display_config", "keybinds", "keyboard", "mouse_touchpad", "power_sleep", "network", "users", "default_apps", "window_rules", "clipboard", "plugins", "about")
              for s in [*page(name), (f"{name} tabs", K("tab", "tab", "tab")), (f"{name} wheel", seq(go(1100, 760), SAY("wheel 3"), S(600))), (f"{name} click", at(1300, 640)), (f"{name} esc", K("esc"))]]
PARTS = {"launcher": LAUNCHER, "notices": NOTICES, "sliders": SLIDERS, "text": TEXT, "control": CONTROL, "tour": TOUR}
