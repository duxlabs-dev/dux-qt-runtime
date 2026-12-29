from moves import *
import datetime
APP = "calendar"
HERE = (548, 300)
MONTH = [
    ("wait", S(1500)), ("hover event", O("Review 1")), ("hover today button", seq(O((353, 76)), S(900))), ("hover search tooltip", seq(O((1008, 76)), S(900))), ("hover off", O(HERE)),
    ("click event", C("Review 1")), ("event wait", S(400)), ("event close", K("esc")), ("click day", C((548, 290))), ("ctrl click", held("ctrl", C("Run 2"))), ("ctrl click 2", held("ctrl", C("Dentist 0"))), ("selection bar", S(300)), ("click empty", C((664, 180))),
    ("right click event", C("Review 1", button="right")), ("menu hover", O("Duplicate")), ("menu away", C((664, 400))), ("right click day", C((664, 400), button="right")), ("esc", K("esc")),
    ("more", C(today_overflow)), ("more hover", O("Home today 2")), ("more away", C((430, 620))), ("shift click", held("shift", C((548, 520)))), ("range drag", D((310, 400), (664, 420))), ("range esc", K("esc")), ("range esc 2", K("esc")),
    ("drag event start", seq(O("Review 1"), P, O((664, 310), steps=8), S(200))), ("drag event drop", R), ("dropped", S(900)), ("drag escape", seq(O("Run 2"), P, O((430, 420), steps=8), K("esc"))), ("release", R),
    ("wheel down", wheel(HERE, 1)), ("wheel wait", S(700)), ("wheel up", wheel(HERE, -1)), ("wheel up wait", S(700)), ("wheel 3", wheel(HERE, 1, 1, 1)), ("wheel 3 wait", S(700)), ("today", C((353, 76))), ("today wait", S(600)),
    ("prev", C((431, 76))), ("prev wait", S(500)), ("next", C((479, 76))), ("next wait", S(500)), ("title", C((720, 76))), ("title esc", K("esc")),
    ("double click day", C((548, 180), times=2)), ("create wait", S(500)), ("create esc", K("esc")), ("create esc 2", K("esc")), ("double click event", C("Dentist 16", times=2)), ("details", S(400)), ("details esc", K("esc")),
]
VIEWS = [
    ("wait", S(1500)), ("week", C("Week")), ("week wait", S(700)), ("week wheel", wheel((700, 500), 1, 1)), ("week wheel up", wheel((700, 500), -1, -1, -1)), ("week wait 2", S(500)), ("week ctrl wheel", held("ctrl", wheel((700, 500), -1))), ("ctrl wheel wait", S(500)),
    ("week drag create", D((500, 420), (500, 520))), ("create wait", S(600)), ("create esc", K("esc")), ("create esc 2", K("esc")), ("week event", C("Home today 1")), ("week event esc", K("esc")), ("week event move", seq(O("Home today 1"), P, O((700, 460), steps=10), S(200))), ("week move drop", R), ("moved", S(900)),
    ("resize", seq(lambda w: (lambda p: (w.a.move(p[0], p[1] + 24, 3), w.press(), w.a.move(p[0], p[1] + 70, 8)))(w.find("Work today 1")), S(200))), ("resize drop", R), ("resized", S(900)),
    ("day", C("Day")), ("day wait", S(600)), ("day drag", D((700, 420), (700, 500))), ("day create", S(500)), ("day esc", K("esc")), ("day esc 2", K("esc")), ("day double", C((700, 300), times=2)), ("day double esc", K("esc", "esc")),
    ("agenda", C("Agenda")), ("agenda wait", S(600)), ("agenda wheel", wheel((700, 500), 1, 1, 1)), ("agenda scroll wait", S(600)), ("agenda bar", D((1080, 200), (1080, 400))), ("agenda bar wait", S(400)), ("agenda event", C(lambda i: i.get("text", "").startswith(("Review ", "Birthday ", "Run ", "Planning ", "Dentist ", "Standup ", "Offsite ", "Lunch with Ada ")))), ("agenda esc", K("esc")),
    ("tasks", C("Tasks")), ("tasks wait", S(500)), ("month", C("Month")), ("month wait", S(500)),
]
SIDE = [
    ("wait", S(1500)), ("hide home", C("Home")), ("hidden", S(500)), ("show home", C("Home")), ("right click calendar", C("Work", button="right")), ("calendar menu away", C(HERE)), ("hover calendar", O("Work")), ("collapse", C("My calendars")), ("collapsed", S(400)), ("expand", C("My calendars")), ("expanded", S(400)),
    ("menu button", C((276, 76))), ("menu wait", S(500)), ("menu button 2", C("menu")), ("menu wait 2", S(500)),
    ("search", C((1008, 76))), ("search type", T("to")), ("search wait", S(700)), ("search wheel", wheel((548, 450), 1, 1)), ("search click", C(has("today 1"))), ("search result", S(500)), ("search esc", K("esc", "esc")),
    ("settings", C((1052, 76))), ("settings wait", S(600)), ("settings wheel", wheel((700, 500), 1, 1, 1)), ("settings scrolled", S(600)), ("settings wheel up", wheel((700, 500), -1, -1, -1)), ("settings up", S(600)), ("settings switch", C((1050, 300))), ("settings esc", K("esc")), ("settings esc 2", K("esc")),
    ("add task", C("Add task")), ("task wait", S(400)), ("task esc", K("esc")), ("add account", C("Add account")), ("account wait", S(500)), ("account wheel", wheel((548, 450), 1, 1)), ("account scrolled", S(500)), ("account esc", K("esc")), ("create", C("Create event")), ("create wait", S(500)),
    ("create date", C(has(f"{datetime.datetime.now(datetime.timezone.utc).date():%b} "), nth=-1)), ("date wait", S(400)), ("date esc", K("esc")), ("create wheel", wheel((400, 450), 1, 1)), ("create scrolled", S(500)), ("create outside", C((900, 700))), ("maximize", C((1044, 24))), ("max wait", S(500)), ("restore", C((1044, 24))),
]
PARTS = {"month": MONTH, "views": VIEWS, "side": SIDE}
