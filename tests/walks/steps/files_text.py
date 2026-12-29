from composition import edits
from moves import *

APP = "files"
def at(x, y=76, times=1, button="left"):
    return lambda w: w.click((x, y), times=times, button=button)
def drag(a, b, y=76): return lambda w: w.drag((a, y), (b, y))
def outside_primary(text): return lambda w: w.a.copy(text, "--primary")

def keyboard_primary(w):
    # Ctrl+C replaces CLIPBOARD. A keyboard selection leaves PRIMARY alone.
    if w.a.client("wl-paste", "-n", "--primary") != b"sentinel":
        raise AssertionError("Keyboard copy replaced PRIMARY")


def rename_primary(w):
    w.click("alpha.txt")
    w.keys("f2")
    w.a.settle()
    try:
        w.keys("ctrl+a")
        w.type("one two three four")
        w.keys("end")
        win = next(d for d in w.a.settle() if d["active"] and d["focus"])
        x, y, _, h = win["focus"]["box"]
        w.drag((x + 3, y + h / 2), (x + 68, y + h / 2))
        selection = next(d["focus"]["sel"] for d in w.a.settle() if d["active"] and d["focus"])
        if not selection or w.a.client("wl-paste", "-n", "--primary").decode() != selection:
            raise AssertionError("PRIMARY does not contain the dragged filename text")
    finally:
        w.keys("esc")


FIELD = [
    ("location", K("ctrl+l")), ("type", seq(K("ctrl+a"), T("one two-three, four_five six"))), ("home", K("home")), ("ctrl right", K("ctrl+right")), ("ctrl right 2", K("ctrl+right")), ("ctrl right 3", K("ctrl+right")), ("ctrl right 4", K("ctrl+right")),
    ("ctrl left", K("ctrl+left")), ("ctrl left 2", K("ctrl+left")), ("ctrl shift right", K("ctrl+shift+right")), ("ctrl shift right 2", K("ctrl+shift+right")), ("shift left", K("shift+left")), ("left collapses", K("left")), ("shift end", K("shift+end")), ("right collapses", K("right")), ("shift home", K("shift+home")), ("end", K("end")),
    ("ctrl backspace", K("ctrl+backspace")), ("ctrl backspace 2", K("ctrl+backspace")), ("undo", K("ctrl+z")), ("undo 2", K("ctrl+z")), ("redo", K("ctrl+shift+z")), ("redo y", K("ctrl+y")), ("undo all", K("ctrl+z", "ctrl+z", "ctrl+z")),
    ("home delete", K("home", "delete")), ("ctrl delete", K("ctrl+delete")), ("undo delete", K("ctrl+z")), ("type mid", seq(K("right", "right"), T("XY"))), ("undo mid", K("ctrl+z")),
    ("select all copy", seq(outside_primary("sentinel"), K("ctrl+a", "ctrl+c"))), ("outside sees", clipboard), ("outside primary", keyboard_primary), ("cut", K("ctrl+x")), ("paste", K("ctrl+v")), ("paste twice", K("ctrl+v")),
    ("outside copy", copied("from\noutside ünï 😀")), ("paste outside", K("ctrl+a", "ctrl+v")), ("backspace emoji", K("backspace")), ("left right emoji", K("left", "left")), ("shift insert", K("shift+insert")), ("ctrl insert", K("ctrl+a", "ctrl+insert")), ("shift delete", K("shift+delete")),
    ("escape", K("esc")), ("again", K("ctrl+l")), ("up", K("up")), ("down", K("down")), ("escape 2", K("esc")),
]
MOUSE = [
    ("location", K("ctrl+l")), ("type", seq(K("ctrl+a"), T("one two-three, four_five six"))), ("click", at(250)), ("double click", at(230, times=2)), ("away", at(400)), ("triple click", at(230, times=3)), ("wait", SAY("sleep 600")),
    ("drag select", drag(200, 300)), ("type over", T("Z")), ("undo", K("ctrl+z")), ("shift click", seq(at(200), SAY("sleep 500"), held("shift", at(280)))), ("shift click back", seq(SAY("sleep 500"), held("shift", at(190)))),
    ("double drag", seq(SAY("sleep 600"), lambda w: w.click((230, 76)), lambda w: w.drag((230, 76), (330, 76)))), ("middle paste", seq(outside_primary("PRIME"), at(180, button="middle"))), ("right click", at(260, button="right")), ("right click away", K("esc")),
    ("back in", K("ctrl+l")), ("long text", seq(K("ctrl+a"), T("abcdefghij klmnopqrst uvwxyz 0123456789 abcdefghij klmnopqrst uvwxyz 0123456789"))), ("long home", K("home")), ("long click right", at(560)), ("long drag out", seq(lambda w: w.over((400, 76)), lambda w: w.press(), lambda w: w.over((700, 76)), SAY("sleep 500"))), ("long release", lambda w: w.release()), ("long end", K("end")), ("long select left", K("ctrl+shift+left", "ctrl+shift+left")), ("escape", K("esc")),
    ("search field", at(720)), ("search type", T("al")), ("clear button", at(840)), ("escape 2", K("esc", "esc")),
    ("primary", rename_primary),
]
INPUT = [
    ("im on", SAY("im on")), ("location", K("ctrl+l")), ("clear", K("ctrl+a", "delete")), ("preedit", SAY("preedit 1 k")), ("preedit 2", SAY("preedit 3 か")), ("preedit 3", SAY("preedit 6 かな")), ("preedit cursor", SAY("preedit 3 かな")), ("commit", SAY("commit 仮名")),
    ("type after", T("ab")), ("preedit mid", seq(K("left"), SAY("preedit 3 に"))), ("preedit gone", SAY("preedit 0 ")), ("preedit over selection", seq(K("ctrl+a"), SAY("preedit 2 zz"))), ("commit over", SAY("commit done")), ("undo", K("ctrl+z")), ("undo 2", K("ctrl+z")),
    ("preedit then click", seq(SAY("preedit 2 qq"), at(200))), ("preedit then escape", seq(SAY("preedit 2 qq"), K("esc"))), ("rename", seq(K("esc"), K("home", "end", "f2"))), ("rename preedit", SAY("preedit 3 か")), ("rename commit", SAY("commit 新")), ("rename enter", K("enter")),
    ("im off", SAY("im off")),
]
NAMES = [
    ("rename", K("home", "end", "f2")), ("rename dot", K("ctrl+left", "ctrl+left")), ("rename shift end", K("shift+end")), ("rename cut", K("ctrl+x")), ("rename empty", K("ctrl+a", "delete")), ("rename enter", K("enter")), ("escape 2", K("esc")),
    ("rename bad", seq(K("f2", "ctrl+a"), T("a/b"))), ("bad enter", K("enter")), ("bad escape", K("esc")), ("shortcut in field", seq(K("ctrl+l"), K("ctrl+t"))), ("ctrl w in field", K("ctrl+l", "ctrl+w")),
]
PARTS = {"field": FIELD, "mouse": MOUSE, "input": INPUT, "names": NAMES, "compose": edits(APP)}
