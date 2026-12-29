from shell_lib import *
at = lambda x, y, **k: (lambda w: (w.a.move(x, y, 4), w.say("sleep 40"), w.click(None, **k)))
def dragging(a, b, steps=14): return seq(go(*a), P, go(*b, steps=steps), S(60), R)
def turn(x, y, *n): return seq(go(x, y), *[seq(SAY(f"wheel {i}"), S(90)) for i in n])
AWAY = at(300, 900)
BAR = [
    ("wait", S(2500)), ("hover launcher", go(22, 23)), ("hover wait", S(900)), ("launcher", at(22, 23)), ("launcher wait", S(600)), ("row hover", go(900, 480)), ("row right", at(900, 480, button="right")), ("row menu wait", S(400)), ("row menu esc", K("esc")), ("list wheel", turn(900, 600, 1, 1)), ("list settled", S(600)), ("list bar", dragging((1254, 420), (1254, 560))), ("outside", AWAY), ("outside wait", S(500)),
    ("clock", at(960, 23)), ("dash wait", S(700)), ("dash month", turn(960, 300, 1)), ("dash settled", S(500)), ("dash outside", AWAY), ("dash closed", S(500)),
    ("weather", at(1045, 23)), ("weather wait", S(600)), ("clock again", at(960, 23)), ("switch wait", S(600)), ("clock closes", at(960, 23)), ("closed", S(500)),
    ("clipboard", at(1661, 23)), ("clipboard wait", S(500)), ("clipboard away", AWAY), ("cpu", at(1713, 23)), ("cpu wait", S(600)), ("cpu away", AWAY), ("bell", at(1827, 23)), ("bell wait", S(600)), ("bell away", AWAY), ("battery", at(1861, 23)), ("battery wait", S(600)), ("battery away", AWAY),
    ("bar right", at(1300, 23, button="right")), ("bar right wait", S(500)), ("bar right esc", K("esc")), ("bar wheel", turn(300, 23, 1, -1)), ("bar wheel wait", S(500)),
]
CONTROL = [
    ("wait", S(2500)), ("control", seq(O("lan"), S(350), C(None))), ("control wait", S(800)), ("control hover", go(1650, 200)), ("control wheel", turn(1650, 200, 1)), ("look", S(10)), ("tile wait", S(600)), ("look 2", S(10)), ("tile wait 2", S(600)), ("slider", dragging((1600, 330), (1750, 330))), ("slider wheel", turn(1650, 330, 1)), ("tile right", at(1600, 200, button="right")), ("right wait", S(500)), ("edit", C("dashboard_2_edit")), ("edit wait", S(600)), ("esc", K("esc")), ("esc 2", K("esc")),
    ("desktop right", at(500, 900, button="right")), ("desktop wait", S(500)), ("desktop hover", go(560, 860)), ("desktop esc", K("esc")), ("dock hover", go(904, 1162)), ("dock wait", S(900)), ("dock right", at(904, 1162, button="right")), ("dock menu", S(500)), ("dock esc", K("esc")), ("dock drag", dragging((904, 1162), (1010, 1162))), ("dock drag wait", S(700)),
]
SETTINGS = [
    ("wait", S(2500)), ("settings", ipc("settings", "open")), ("settings wait", S(1200)), ("page wheel", turn(1100, 900, 1, 1, 1)), ("page settled", S(700)), ("page bar", dragging((1500, 500), (1500, 300))), ("page bar wait", S(500)), ("nav wheel", turn(560, 700, 1, 1)), ("nav settled", S(600)), ("motion", C("Motion")), ("motion wait", S(800)), ("slider hover", go(1300, 500)), ("bar page", C("Bar")), ("bar wait", S(900)), ("bar wheel", turn(1100, 700, 1, 1, 1, 1)), ("bar settled", S(700)),
    ("access", C("Accessibility")), ("access wait", S(900)), ("sound", C("Sound & media")), ("sound wait", S(900)), ("search", C((560, 154))), ("type", T("font")), ("search wait", S(800)), ("result", K("down", "enter")), ("result wait", S(1000)), ("maximize", C("fullscreen")), ("max wait", S(600)), ("close", C("close")), ("closed", S(500)),
]
PARTS = {"bar": BAR, "control": CONTROL, "settings": SETTINGS}
