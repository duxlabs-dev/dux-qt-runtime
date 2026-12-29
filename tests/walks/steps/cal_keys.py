from moves import *
APP = "calendar"
A = [
    ("wait", S(1500)), ("left", K("left")), ("right right", K("right", "right")), ("down", K("down")), ("up", K("up")), ("shift right", K("shift+right", "shift+right")), ("escape range", K("esc")),
    ("tab event day", K("tab")), ("tab event day 2", K("tab")), ("shift tab", K("shift+tab")), ("page down", K("pgdown")), ("page up", K("pgup")), ("] [", K("]", "[")), ("} {", K("}", "{")), ("t", K("t")),
    ("enter", K("enter")), ("enter again", K("enter")), ("escape a", K("esc")), ("escape b", K("esc")),
    ("week", K("w")), ("week wait", S(500)), ("week right", K("right")), ("week down", K("down")), ("week tab", K("tab")), ("week enter", K("enter")), ("week escape", K("esc")), ("week escape 2", K("esc")),
    ("day", K("d")), ("day wait", S(500)), ("day down", K("down")), ("day down 2", K("down")), ("day enter", K("enter")), ("day escape", K("esc")), ("day right", K("right")),
    ("agenda", K("a")), ("agenda wait", S(500)), ("agenda down", K("down")), ("agenda down 2", K("down", "down")), ("agenda up", K("up")), ("agenda enter", K("enter")), ("agenda escape", K("esc")), ("agenda end", K("pgdown")),
    ("month", K("ctrl+3")), ("month wait", S(500)), ("today", K("t")), ("ctrl a", K("ctrl+a")), ("menu", K("menu")), ("menu down", K("down")), ("menu down 2", K("down")), ("menu up", K("up")), ("menu escape", K("esc")),
    ("copy paste", K("ctrl+c", "right", "ctrl+v")), ("pasted", S(1000)), ("undo toast", S(300)), ("select", K("ctrl+a")), ("delete", K("delete")), ("delete tab", K("tab")), ("delete tab 2", K("tab")), ("delete escape", K("esc")),
    ("delete again", K("delete")), ("delete enter", K("enter")), ("deleted", S(1000)), ("duplicate", K("t", "ctrl+a", "ctrl+d")), ("duplicated", S(800)), ("cut", K("ctrl+a", "ctrl+x")), ("cut paste", K("left", "ctrl+v")), ("cut pasted", S(1000)),
]
B = [
    ("wait", S(1500)), ("create", K("c")), *each("create tab", "tab", 14), ("create shift tab", K("shift+tab")), ("create escape", K("esc")), ("create escape 2", K("esc")),
    ("create 2", K("ctrl+n")), ("title", T("Walked event")), ("title tab", K("tab")), ("space", K("space")), ("space back", K("space")), ("save", K("ctrl+enter")), ("save wait", S(1000)), ("save enter", K("enter")), ("saved", S(1000)), ("esc", K("esc")), ("esc 2", K("esc")),
    ("go to", K("g")), ("go to type", T("24")), ("go to tab", K("tab")), ("go to tab 2", K("tab")), ("go to tab 3", K("tab")), ("go to escape", K("esc")), ("go to again", K("g")), ("go to date", seq(K("ctrl+a"), T("2027-02-14"))), ("go to enter", K("enter")),
    ("today", K("t")), ("search", K("ctrl+f")), ("search type", T("rev")), ("search wait", S(700)), ("search down", K("down")), ("search page", K("pgdown")), ("search up", K("up")), ("search tab", K("tab")), ("search enter", K("enter")), ("search opened", S(400)), ("search escape", K("esc")), ("search escape 2", K("esc")),
    ("slash", K("/")), ("slash escape", K("esc")), ("ctrl p", K("ctrl+p")), ("ctrl p escape", K("esc")),
    ("sidebar", K("s")), *each("sidebar down", "down", 6), ("sidebar left", K("left")), ("sidebar right", K("right")), ("sidebar space", K("space")), ("sidebar space 2", K("space")), ("sidebar rename", K("r")), ("rename type", T("New")), ("rename escape", K("esc")), ("sidebar delete", K("delete")), ("sidebar delete escape", K("esc")), ("sidebar up", K("up", "up", "up", "up", "up", "up")), ("sidebar enter", K("enter")), ("sidebar enter escape", K("esc")), ("sidebar leave", K("esc")),
]
D = [
    ("wait", S(1500)), ("help", K("?")), ("help down", K("down")), ("help tab", K("tab")), ("help escape", K("esc")), ("after help", K("right")),
    ("settings", K("ctrl+,")), *each("settings tab", "tab", 12), ("settings shift tab", K("shift+tab")), ("settings down", K("down")), ("settings right", K("right")), ("settings space", K("space")), ("settings space wait", S(400)), ("settings escape", K("esc")),
    ("settings page", K("pgdown")), ("settings end", K("end")), ("settings enter", K("enter")), ("settings escape 2", K("esc")), ("settings again", K("ctrl+,")), ("settings close", K("ctrl+q")),
    ("tasks", K("ctrl+5")), ("tasks tab", K("tab")), ("tasks down", K("down")), ("back", K("ctrl+1")), ("close", K("ctrl+q")),
]
PARTS = {"a": A, "b": B, "d": D}
