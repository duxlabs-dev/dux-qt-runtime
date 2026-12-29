from composition import edits
from moves import *

APP = "calendar"
def at(x, y=92, times=1, button="left", where=None):
    return lambda w: w.click((x, y, where), times=times, button=button)
def drag(a, b, y=92): return lambda w: w.drag((a, y, "EventDetailsModal"), (b, y, "EventDetailsModal"))

OPEN = [("create", K("c")), ("create wait", SAY("sleep 700"))]
FIELD = OPEN + [
    ("title", at(200, where="EventDetailsModal")), ("type", T("one two-three, four_five six")), ("home", K("home")), ("ctrl right", K("ctrl+right", "ctrl+right")), ("shift ctrl right", K("ctrl+shift+right")), ("double click", at(120, where="EventDetailsModal", times=2)), ("wait", SAY("sleep 600")), ("triple", at(120, where="EventDetailsModal", times=3)), ("wait 2", SAY("sleep 600")), ("drag select", drag(100, 180)),
    ("copy", K("ctrl+c")), ("outside", clipboard), ("end paste", K("end", "ctrl+v")), ("undo", K("ctrl+z")), ("cut", K("ctrl+a", "ctrl+x")), ("undo cut", K("ctrl+z")), ("redo cut", K("ctrl+shift+z")), ("paste", K("ctrl+v")), ("ctrl backspace", K("ctrl+backspace")), ("undo word", K("ctrl+z")),
    ("im on", SAY("im on")), ("preedit", SAY("preedit 3 か")), ("commit", SAY("commit 仮名")), ("im off", SAY("im off")), ("right click", at(200, where="EventDetailsModal", button="right")), ("right esc", K("esc")),
    ("tab", K("tab")), ("tab 2", K("tab")), ("tab 3", K("tab")), ("tab 4", K("tab")), ("tab 5", K("tab")), ("tab 6", K("tab")), ("tab 7", K("tab")), ("tab 8", K("tab")), ("back", K("shift+tab", "shift+tab")),
]
note = seq(wheel((280, 500, "EventDetailsModal"), *[1] * 12), S(700))
AREA = OPEN + [
    ("title", seq(at(200, where="EventDetailsModal"), T("Area"))), ("scroll down", note), ("area", C(lambda i: i["box"][3] > 40, kind="field", where="EventDetailsModal")), ("lines", seq(T("first line"), K("enter"), T("second longer line"), K("enter"), T("third"))), ("up", K("up")), ("up 2", K("up")), ("shift down", K("shift+down")), ("end", K("end")), ("ctrl home", K("ctrl+home")), ("ctrl shift end", K("ctrl+shift+end")), ("copy", K("ctrl+c")), ("outside", clipboard),
    ("type over", T("x")), ("undo", K("ctrl+z")), ("undo 2", K("ctrl+z")), ("redo", K("ctrl+shift+z")), ("many lines", seq(K("ctrl+end"), *[seq(K("enter"), T(f"line {i}")) for i in range(9)])), ("page up", K("pgup")), ("ctrl home 2", K("ctrl+home")), ("page down", K("pgdown")), ("wheel in area", seq(O((200, 540, "EventDetailsModal")), SAY("wheel -1"), SAY("sleep 500"))),
    ("tab in area", K("tab")), ("select all", K("ctrl+a")), ("cut", K("ctrl+x")), ("undo cut", K("ctrl+z")), ("im on", SAY("im on")), ("preedit", SAY("preedit 3 か")), ("commit", SAY("commit 仮名")), ("im off", SAY("im off")), ("esc", K("esc")),
]
SMALL = [
    ("wait", SAY("sleep 1500")), ("search", K("ctrl+f")), ("search type", T("rev")), ("search wait", SAY("sleep 600")), ("search word", K("ctrl+backspace")), ("search again", T("dent")), ("search wait 2", SAY("sleep 600")), ("search down", K("down", "down")), ("search home", K("shift+home")), ("search esc", K("esc")), ("search esc 2", K("esc")),
    ("goto", K("g")), ("goto type", T("2027-02-03")), ("goto left", K("left", "left", "backspace")), ("goto undo", K("ctrl+z")), ("goto enter", K("enter")), ("goto wait", SAY("sleep 500")), ("today", K("t")), ("today wait", SAY("sleep 500")),
    ("menu", C("Work", button="right")), ("rename", C(lambda i: str(i.get("text", "")).startswith("Rename"))), ("rename wait", SAY("sleep 400")), ("rename end", K("end")), ("rename type", T(" 2")), ("rename esc", K("esc")),
    ("task", C("Add task")), ("task wait", SAY("sleep 500")), ("task type", T("Buy milk")), ("task tab", K("tab")), ("task type 2", T("2 l")), ("task back", K("shift+tab")), ("task cut", K("ctrl+x")), ("task undo", K("ctrl+z")), ("task esc", K("esc")), ("task esc 2", K("esc")),
]
def check_password_copy(w):
    if clipboard(w) != "untouched":
        raise AssertionError("Copy from a password field changed the clipboard")


ACCOUNT = [
    ("wait", SAY("sleep 1500")), ("add account", C("Add account")), ("account wait", SAY("sleep 700")), ("caldav", C(lambda i: "CalDAV" in str(i.get("text", "")))), ("caldav wait", SAY("sleep 500")), ("seed clipboard", copied("untouched")), ("type", T("https://dav.example.com/x")), ("tab 2", K("tab")), ("type 2", T("me")), ("tab 3", K("tab")), ("type 3", T("se cret")), ("shift home", K("shift+home")), ("copy", K("ctrl+c")), ("outside", check_password_copy), ("ctrl left", K("end", "ctrl+left")), ("ctrl backspace", K("end", "ctrl+backspace")), ("undo", K("ctrl+z")), ("type 4", T("abc")), ("eye", K("tab")), ("eye space", K("space")), ("tab 4", K("tab")), ("tab 5", K("tab")), ("tab 6", K("tab")), ("esc", K("esc")), ("esc 2", K("esc")),
]
REST = [
    ("wait", SAY("sleep 1500")), ("add task", C("Add task")), ("task wait", SAY("sleep 500")), ("task esc", K("esc")), ("add account", C("Add account")), ("account wait", SAY("sleep 600")), ("account wheel", seq(O((280, 400)), SAY("wheel 1"), SAY("wheel 1"))), ("account scrolled", SAY("sleep 500")), ("account esc", K("esc")),
    ("create", C("Create event")), ("create wait", SAY("sleep 600")), ("create wheel", seq(O((280, 400)), SAY("wheel 1"), SAY("wheel 1"))), ("create scrolled", SAY("sleep 500")), ("create esc", K("esc")),
    ("settings", C((1052, 76))), ("settings wait", SAY("sleep 700")), ("switch", at(823, 184)), ("quit", C("Quit")), ("sync", C("30 minutes")), ("sync wait", SAY("sleep 400")), ("sync wheel", SAY("wheel 1")), ("sync pick", C("1 hour")), ("language", C("System default")), ("language wait", SAY("sleep 400")), ("language outside", at(500, 80)), ("appearance", C("Appearance")), ("appearance wait", SAY("sleep 500")), ("appearance wheel", seq(O((600, 400)), *[SAY("wheel 1")] * 4)), ("appearance scrolled", SAY("sleep 600")), ("bar drag", lambda w: w.drag((872, 300), (872, 120))), ("esc", K("esc")),
    ("maximize", C((1044, 24))), ("max wait", SAY("sleep 500")), ("restore", C((1044, 24))),
]
PARTS = {"field": FIELD, "area": AREA, "small": SMALL, "account": ACCOUNT, "rest": REST, "compose": edits(APP)}
