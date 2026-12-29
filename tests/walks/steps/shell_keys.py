from shell_lib import *
LAUNCH = [
    ("wait", S(2500)), ("open", ipc("spotlight", "open")), ("open wait", S(600)), ("type", T("te")), ("type wait", S(500)), ("down", K("down")), ("down 2", K("down")), ("up", K("up")), ("tab", K("tab")), ("tab 2", K("tab")), ("shift tab", K("shift+tab")), ("end", K("end")), ("ctrl backspace", K("ctrl+backspace")), ("empty wait", S(500)),
    ("pagedown", K("pgdown")), ("ctrl n", K("ctrl+n")), ("ctrl p", K("ctrl+p")), ("left", K("left")), ("right", K("right")), ("calc", T("2+3")), ("calc wait", S(500)), ("select", K("shift+home")), ("cut", K("ctrl+x")), ("undo", K("ctrl+z")), ("escape", K("esc")), ("escape 2", K("esc")), ("closed", S(500)),
    ("again", ipc("spotlight", "toggle")), ("mail", T("mail")), ("mail wait", S(500)), ("enter", K("enter")), ("started", S(700)),
    ("query", ipc("spotlight", "openQuery", "cal")), ("query wait", S(500)), ("query type", T("c")), ("query esc", K("esc")), ("query closed", S(500)),
]
PANELS = [
    ("wait", S(2500)), ("power", ipc("powermenu", "open")), ("power wait", S(500)), ("power down", K("down")), ("power right", K("right")), ("power tab", K("tab")), ("power up", K("up")), ("power esc", K("esc")), ("power closed", S(500)),
    ("clip", ipc("clipboard", "open")), ("clip wait", S(500)), ("clip type", T("ab")), ("clip down", K("down")), ("clip tab", K("tab")), ("clip esc", K("esc")), ("clip esc 2", K("esc")), ("clip closed", S(500)),
    ("dash", ipc("dash", "open", "overview")), ("dash wait", S(600)), ("dash tab", K("tab")), ("dash tab 2", K("tab")), ("dash right", K("right")), ("dash right 2", K("right")), ("dash down", K("down")), ("dash enter", K("enter")), ("dash esc", K("esc")), ("dash closed", S(500)),
    ("control", ipc("control-center", "toggle")), ("control wait", S(600)), ("control tab", K("tab")), ("control tab 2", K("tab")), ("control right", K("right")), ("control space", K("space")), ("control space wait", S(1000)), ("control back", K("shift+tab")), ("control esc", K("esc")), ("control esc 2", K("esc")), ("control closed", S(500)),
    ("processes", ipc("processlist", "open")), ("processes wait", S(600)), ("processes type", T("sway")), ("processes down", K("down")), ("processes tab", K("tab")), ("processes esc", K("esc")), ("processes esc 2", K("esc")), ("processes closed", S(500)),
]
NOTES = [
    ("wait", S(2500)), ("notepad", ipc("notepad", "toggle")), ("notepad wait", S(600)), ("type", seq(T("first line"), K("enter"), T("second"))), ("up", K("up")), ("shift end", K("shift+end")), ("copy", K("ctrl+c")), ("paste", K("ctrl+end", "ctrl+v")), ("undo", K("ctrl+z")), ("undo 2", K("ctrl+z")), ("redo", K("ctrl+shift+z")), ("find", K("ctrl+f")), ("find type", T("sec")), ("find enter", K("enter")), ("find esc", K("esc")), ("tab", K("tab")), ("new tab", K("ctrl+t")), ("new type", T("other")), ("im", SAY("im on")), ("preedit", SAY("preedit 3 か")), ("commit", SAY("commit 仮名")), ("im off", SAY("im off")), ("esc", K("esc")), ("esc 2", K("esc")), ("closed", S(500)),
]
SETTINGS = [
    ("wait", S(2500)), ("open", ipc("settings", "open")), ("open wait", S(1200)), ("tab", K("tab")), ("tab 2", K("tab")), ("tab 3", K("tab")), ("shift tab", K("shift+tab")), ("down", K("down")), ("down 2", K("down")), ("enter", K("enter")), ("enter wait", S(600)), ("ctrl tab", K("ctrl+tab")), ("ctrl tab wait", S(600)), ("ctrl f", K("ctrl+f")), ("search", T("clock")), ("search wait", S(700)), ("search down", K("down")), ("search enter", K("enter")), ("found", S(1000)), ("tab 4", K("tab")), ("tab 5", K("tab")), ("space", K("space")), ("tab 6", K("tab")), ("esc", K("esc")), ("esc 2", K("esc")), ("closed", S(500)),
]
LOCK = [
    ("wait", S(2500)), ("demo", ipc("lock", "demo")), ("demo wait", S(1500)), ("type", T("se cret")), ("left", K("left", "left")), ("select", K("shift+home")), ("copy", K("ctrl+c")), ("type over", T("ab")), ("backspace", K("backspace")), ("ctrl backspace", K("ctrl+backspace")), ("undo", K("ctrl+z")), ("caps", T("AB")), ("enter", K("enter")), ("enter wait", S(1200)), ("again", T("x")), ("tab", K("tab")), ("tab 2", K("tab")), ("esc", K("esc")), ("esc 2", K("esc")), ("closed", S(800)),
]
PARTS = {"launch": LAUNCH, "panels": PANELS, "notes": NOTES, "settings": SETTINGS, "lock": LOCK}
