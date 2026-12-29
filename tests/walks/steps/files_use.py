from moves import *
APP = "files"
AWAY = (400, 540)
DND = [
    ("take", carry("beta.txt", "gamma.md")), ("over folder", O("Documents")), ("over row", O("delta.log")), ("over folder 2", O("Downloads")), ("shift moves", lambda w: w.hold("shift")), ("shift nudge", O("Downloads", dx=6)), ("shift let", lambda w: w.let("shift")),
    ("ctrl copies", lambda w: w.hold("ctrl")), ("ctrl nudge", O("Downloads", dx=12)), ("ctrl let", lambda w: w.let("ctrl")), ("alt asks", lambda w: w.hold("alt")), ("alt nudge", O("Downloads", dx=18)), ("alt let", lambda w: w.let("alt")), ("nudge", O("Downloads", dx=24)), ("over sidebar", O("Trash")), ("over preview", O((800, 200))), ("over tab", O((100, 24))), ("back to folder", O("Downloads")), ("drop", R), ("dropped", S(800)),
    ("into it", C("Downloads", times=2)), ("moved here", S(400)), ("out", K("alt+up")), ("undo", K("ctrl+z")), ("undone", S(600)),
    ("shift drag", held("shift", D("alpha.txt", "Documents"))), ("shift dropped", S(800)), ("alt drag", held("alt", D("delta.log", "Documents"))), ("alt dropped", S(500)), ("ask link", K("down", "down", "enter")), ("linked", S(700)), ("undo link", K("ctrl+z")), ("undo shift", K("ctrl+z")), ("undone 2", S(600)),
    ("folder on itself", D("Documents", "Documents")), ("file on file", D("beta.txt", "gamma.md")), ("folder in folder", D("Pictures", "Documents")), ("folder moved", S(800)), ("undo folder", K("ctrl+z")), ("undone 3", S(600)),
    ("grid", K("ctrl+2")), ("grid settled", S(500)), ("grid take", carry(has("alpha"), has("Pictures"))), ("grid drop", R), ("grid dropped", S(800)), ("grid undo", K("ctrl+z")), ("grid undone", S(500)), ("columns", K("ctrl+3")), ("columns settled", S(500)), ("column take", carry("beta.txt", "Downloads")), ("column escape", K("esc")), ("column release", R),
    ("split", seq(K("alt+home"), S(700), K("ctrl+1"), K("f3"))), ("split settled", S(600)), ("to other pane", D("alpha.txt", "Documents", end_how={"nth": -1})), ("other dropped", S(800)), ("click after", C("beta.txt")), ("wheel after", wheel((330, 300), 1)),
]
RENAME = [
    ("click", C("alpha.txt")), ("f2", K("f2")), ("stem only", T("one")), ("caret by mouse", C(typing, dx=-20)), ("type there", T("X")), ("word", K("ctrl+backspace")), ("undo", K("ctrl+z")), ("all", K("ctrl+a")), ("select two", K("home", "shift+right", "shift+right")), ("cut", K("ctrl+x")), ("paste", K("end", "ctrl+v")), ("enter", K("enter")), ("renamed", S(500)), ("down", K("down")),
    ("undo rename", K("ctrl+z")), ("undone", S(500)), ("taken", seq(C("alpha.txt"), K("f2", "ctrl+a"), T("beta.txt"))), ("taken enter", K("enter")), ("taken wait", S(500)), ("taken esc", K("esc", "esc")),
    ("empty", seq(C("gamma.md"), K("f2", "ctrl+a", "delete"))), ("empty enter", K("enter")), ("empty esc", K("esc")), ("dots", seq(C("gamma.md"), K("f2", "ctrl+a"), T(".."))), ("dots enter", K("enter")), ("dots esc", K("esc")),
    ("tab in field", seq(C("gamma.md"), K("f2", "tab"))), ("after tab", K("esc")), ("click other", seq(C("gamma.md"), K("f2"), T("new"), C("beta.txt"))), ("took it", S(500)), ("wheel while", seq(C("beta.txt"), K("f2"), wheel((400, 300), 1))), ("wheel esc", K("esc")),
    ("long", seq(C(has("a very long")), K("f2"))), ("long end", K("end")), ("long type", T(" and longer")), ("long home", K("home")), ("long esc", K("esc")), ("folder", seq(C("Documents"), K("f2"))), ("folder type", T("Papers 2.0")), ("folder enter", K("enter")), ("folder wait", S(500)), ("folder open", C("Papers 2.0", times=2)), ("inside", S(400)), ("up", K("alt+up")),
    ("many", seq(C("beta.txt"), held("ctrl", C("delta.log")), K("f2"))), ("many wait", S(400)), ("many esc", K("esc", "esc")), ("grid", seq(K("ctrl+2"), S(500), C("alpha.txt"), K("f2"))), ("grid type", T("tile")), ("grid enter", K("enter")), ("grid wait", S(500)), ("columns", seq(K("ctrl+3"), S(500), C("delta.log"), K("f2"))), ("columns type", T("col")), ("columns away", C("Downloads")), ("columns wait", S(500)),
    ("new", seq(K("ctrl+1"), S(400), K("ctrl+shift+n"))), ("new type", T("Many")), ("new taken", K("enter")), ("new more", T(" more")), ("new enter", K("enter")), ("new wait", S(500)), ("new undo", K("ctrl+z")), ("new undone", S(500)),
]
pick = lambda t: seq(O(t, nth=-1), S(100), C(None))
def menu(t, keep=False):
    # Dismiss operation popups before trying to open a different menu.
    return seq(S(0) if keep else seq(K("esc"), S(250)), C(t, button="right", dx=0 if isinstance(t, tuple) else -60), S(350))
MENUS = [
    ("new document", seq(menu(AWAY), pick("New document"))), ("new document wait", S(400)), ("new document esc", K("esc", "esc")), ("select all", seq(menu(AWAY), pick("Select all"))), ("all gone", K("esc")), ("hidden", seq(menu(AWAY), pick("Show hidden files"))), ("hidden shown", S(400)), ("hidden again", K("ctrl+h")),
    ("file", menu("beta.txt")), ("open with", pick("Open with")), ("open with wait", S(500)), ("open with esc", K("esc")), ("open with esc 2", K("esc")), ("copy", seq(menu("beta.txt"), pick("Copy"))), ("paste", seq(menu(AWAY), pick("Paste"))), ("pasted", S(800)), ("duplicate", seq(menu("alpha.txt"), pick("Duplicate"))), ("duplicated", S(800)),
    ("copy to", seq(menu("alpha.txt"), pick("Copy to…"))), ("copy to wait", S(700)), ("copy to esc", K("esc")), ("cut", seq(menu("gamma.md"), pick("Cut"))), ("cut shows", S(300)), ("paste into", seq(menu("Downloads"), pick("Paste into folder"))), ("pasted into", S(1200)), ("cut gone", K("esc")),
    ("compress", seq(menu("alpha.txt"), pick("Compress…"))), ("compress wait", S(500)), ("compress name", seq(K("ctrl+a"), T("packed"))), ("compress create", C("Create")), ("compressed", S(1200)), ("extract", seq(menu(has("packed")), pick("Extract here"))), ("extracted", S(1200)),
    ("path", seq(menu("alpha.txt"), pick("Copy location path"))), ("path held", clipboard), ("name", seq(menu("alpha.txt"), pick("Copy name"))), ("name held", clipboard), ("bookmark", seq(menu("Pictures"), pick("Add to bookmarks"))), ("bookmarked", S(400)), ("bookmark menu", menu("Pictures")), ("bookmark menu esc", K("esc")),
    ("appearance", seq(menu("Documents"), wheel("Delete permanently", 2), S(400), pick("Folder appearance"))), ("appearance wait", S(500)), ("appearance tab", K("tab", "tab", "right")), ("appearance esc", K("esc")), ("properties", seq(menu("alpha.txt"), pick("Properties"))), ("properties wait", S(500)), ("permissions", C("Permissions")), ("permissions wait", S(400)), ("properties esc", K("esc")),
    ("menu of all", seq(K("ctrl+a"), menu("alpha.txt", keep=True))), ("with selection", pick("New folder with selection")), ("with wait", S(500)), ("with type", T("bundle")), ("with esc", K("esc")), ("with undo", seq(K("esc", "ctrl+z"), S(900))),
    ("trash", seq(menu("alpha.txt"), pick("Move to Trash"))), ("trashed", S(800)), ("to trash", C("Trash")), ("in trash", S(500)), ("trash menu", menu("alpha.txt")), ("restore", pick("Restore")), ("restored", S(700)), ("trash empty menu", menu(AWAY)), ("esc", K("esc")), ("recent", C("Recent")), ("recent wait", S(500)),
    ("sidebar menu", menu("Home")), ("sidebar menu esc", K("esc")), ("header menu", seq(C("Home"), S(300), menu("Name"))), ("header pick", K("down", "enter")), ("header esc", K("esc")), ("press and slide", seq(O("beta.txt"), lambda w: w.press("right"), S(300), O(AWAY), lambda w: w.release("right"))), ("slide esc", K("esc")), ("edge", menu((680, 560))), ("edge esc", K("esc")),
]
FIFTEEN = lambda i: "item" in str(i.get("text")) and str(i["text"]).endswith("5.txt")
SEARCH = [
    ("open", K("ctrl+f")), ("letter", T("t")), ("more", T("xt")), ("wait", S(700)), ("down", K("down", "down")), ("shift down", K("shift+down")), ("page", K("pgdown")), ("field again", K("ctrl+f")), ("erase", K("backspace", "backspace")), ("wait 2", S(700)), ("home end", K("home", "shift+end")), ("replace", seq(T("item-01"), S(400), K("enter"))), ("wait 3", S(800)),
    ("wheel", wheel((450, 400), 1, 1)), ("click result", C(FIFTEEN)), ("menu", seq(C((640, 528), button="right"), S(300))), ("containing", C(lambda i: "ontaining" in str(i.get("text")))), ("there", S(800)), ("back", K("alt+left")), ("back wait", S(700)), ("esc", K("esc")), ("esc 2", K("esc")),
    ("chips", seq(C((720, 76)), T("rep"))), ("chips wait", S(700)), ("subfolders", K("enter")), ("sub wait", S(900)), ("contents", C("Fuzzy")), ("contents wait", S(700)), ("contents off", C("Fuzzy")), ("regex", C("Regex")), ("regex type", seq(K("ctrl+f", "ctrl+a"), T("^d.*\\.(json|log)$"))), ("regex wait", S(700)), ("bad regex", seq(K("ctrl+a"), T("(["))), ("bad wait", S(600)), ("regex off", C("Regex")),
    ("focus chips", K("alt+f")), ("chip right", K("right", "right")), ("chip space", K("space")), ("chip wait", S(500)), ("chip tab", K("tab")), ("none", seq(K("ctrl+f", "ctrl+a"), T("zzz"))), ("none wait", S(700)), ("clear", C((840, 76))), ("cleared", S(400)), ("home scope", K("ctrl+shift+f")), ("home type", T("notes")), ("home wait", S(700)), ("open it", K("down", "shift+enter")), ("opened", S(500)), ("leave", K("esc", "esc")),
    ("jump", K("ctrl+shift+k")), ("jump type", T("doc")), ("jump wait", S(400)), ("jump enter", K("enter")), ("jumped", S(500)), ("filter", T("da")), ("filter wait", S(400)), ("filter enter", K("enter")), ("filter esc", K("esc")),
]
TABS = [
    ("new", K("ctrl+t")), ("documents", C("Documents", times=2)), ("open wait", S(400)), ("new 2", K("ctrl+t")), ("pictures", seq(K("alt+home"), S(400), C("Pictures", times=2), S(400))), ("in new tab", seq(K("ctrl+t"), S(300), K("alt+home"), S(400), C("Many", kind="text"), K("shift+enter"))), ("opened", S(500)), ("first", K("alt+1")), ("third", K("alt+3")), ("next", K("ctrl+tab")), ("around", K("ctrl+tab", "ctrl+tab")),
    ("hover tab", seq(O((330, 24)), S(900))), ("move right", K("ctrl+shift+pgdown")), ("move left", K("ctrl+shift+pgup")), ("take tab", carry((100, 24), (250, 24), (420, 24))), ("drop tab", R), ("tab settled", S(400)), ("take tab back", carry((420, 24), (60, 24))), ("tab esc", K("esc")), ("tab release", R),
    ("wheel tabs", wheel((330, 24), 1, 1)), ("tab menu", seq(C((250, 24), button="right"), S(300))), ("tab menu down", K("down", "down")), ("tab menu enter", K("enter")), ("tab menu done", S(500)), ("many", K(*["ctrl+t"] * 8)), ("many settled", S(600)), ("many wheel", wheel((330, 24), 3)), ("many end", K("alt+9")), ("many first", K("alt+1")),
    ("overview", C((888, 76))), ("overview wait", S(600)), ("overview right", K("right", "right")), ("overview delete", K("delete")), ("overview enter", K("enter")), ("overview gone", S(500)), ("overview 2", C((888, 76))), ("overview 2 wait", S(600)), ("overview hover", O((300, 300))), ("overview click", C((300, 300))), ("overview clicked", S(500)),
    ("close", K("ctrl+w", "ctrl+w", "ctrl+w")), ("reopen", K("ctrl+shift+t", "ctrl+shift+t")), ("reopened", S(500)), ("middle", C((250, 24), button="middle")), ("double click bar", C((560, 24), times=2)), ("double wait", S(600)), ("double again", C((560, 24), times=2)), ("double wait 2", S(600)),
]
def preview_copy(w):
    selected = next(d["focus"].get("sel") for d in w.a.dump() if d["active"] and d["focus"])
    if not selected or "x" not in selected:
        raise AssertionError("No log text selected")
    for args in [(), ("--primary",)]:
        if w.a.client("wl-paste", "-n", *args).decode() != selected:
            raise AssertionError(f"Wrong preview selection for wl-paste {args}")


PREVIEW = [
    ("text", C("delta.log")), ("text wait", S(500)), ("text wheel", wheel((800, 180), 2)), ("text finger", lambda w: [w.say("finger 0 12") and w.say("sleep 16") for _ in range(12)]), ("text lift", SAY("lift")), ("text page", K("alt+pgdown")), ("text page up", K("alt+pgup")), ("text drag", D((730, 174), (800, 254))), ("text copy", K("ctrl+c")), ("text held", preview_copy), ("text menu", C((800, 180), button="right")), ("text menu esc", K("esc")),
    ("text select", C((780, 140), times=2)), ("details wheel", wheel((800, 450), 1)), ("folder", C("Many")), ("folder wait", S(500)), ("markdown", C("gamma.md")), ("markdown wait", S(400)), ("strip", seq(C("Many"), held("shift", C("gamma.md")))), ("strip wait", S(500)), ("strip click", C((752, 588))), ("strip wheel", wheel((800, 588), 1)), ("strip next", K("shift+space")), ("strip next 2", K("shift+space", "shift+space")), ("strip drag", D((880, 588), (740, 588))), ("strip settled", S(700)),
    ("wider", K("ctrl+alt+left", "ctrl+alt+left")), ("narrower", K("ctrl+alt+right")), ("reset", K("ctrl+alt+0")), ("split", D((706, 300), (560, 300))), ("split far", D((560, 300), (200, 300))), ("split double", C((560, 300), times=2)), ("reset 2", K("ctrl+alt+0")),
    ("pictures", seq(K("esc"), C("Pictures", times=2), S(500))), ("image", C("shot-1.png", kind="text")), ("image wait", S(500)), ("large", K("f4")), ("large wait", S(600)), ("next", K("right")), ("next wait", S(500)), ("zoom", K("+")), ("zoom 2", K("+", "+")), ("pan", D((480, 300), (400, 250))), ("pan flick", seq(O((480, 300)), P, O((560, 340), steps=3), R, S(700))), ("wheel zoom", held("ctrl", wheel((480, 300), -1, -1))), ("rotate", K("r")), ("zoom out", K("-")), ("double", C((480, 300), times=2)), ("double wait", S(500)), ("zero", K("0")), ("esc", K("esc")), ("esc wait", S(500)),
    ("off", K("space")), ("off click", C("shot-2.png", kind="text")), ("on", K("space")), ("on wait", S(500)),
]
PARTS = {"dnd": DND, "rename": RENAME, "menus": MENUS, "search": SEARCH, "tabs": TABS, "preview": PREVIEW}
