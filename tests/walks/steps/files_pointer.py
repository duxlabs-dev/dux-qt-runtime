from moves import *
APP = "files"
ONE = [
    ("hover alpha", O("alpha.txt")), ("hover trash", O("Trash")), ("hover sort button tooltip", seq(O((396, 600)), S(1200))), ("hover leaves", O((400, 540))),
    ("click alpha", C("alpha.txt")), ("ctrl click beta", held("ctrl", C("beta.txt"))), ("shift click gamma", held("shift", C("gamma.md"))),
    ("ctrl click again", held("ctrl", C("beta.txt"))), ("click empty", C((400, 540))),
    ("press alpha", seq(O("alpha.txt"), lambda w: w.press())), ("release alpha", lambda w: w.release()),
    ("press, leave, release", seq(O("beta.txt"), lambda w: w.press(), O((50, 500)), lambda w: w.release())), ("clear", C((400, 540))),
    ("band", D((400, 540), (330, 380))), ("band ctrl", held("ctrl", D((500, 540), (330, 430)))), ("band clear", C((400, 540))),
    ("right click alpha", C("alpha.txt", button="right")), ("menu hover", O("Copy")), ("menu outside", C((800, 560))),
    ("right click other", C("beta.txt", button="right")), ("right click elsewhere", C("gamma.md", button="right")), ("outside 2", C((800, 560))),
    ("right click empty", C((400, 540), button="right")), ("escape", K("esc")),
    ("double click Documents", C("Documents", times=2)), ("double click file", C("report.txt", times=2)), ("back button", C((24, 76))), ("forward button", C((68, 76))), ("up button", C((112, 76))),
    ("header size", C("Size", kind="text")), ("header size again", C("Size", kind="text")), ("header name", C("Name")),
    ("header right click", C("Name", button="right")), ("header menu away", C((800, 560))),
    ("column resize", D((560, 144), (500, 144))),
    ("context rename", seq(C("alpha.txt", button="right"), S(300), C("Rename"))), ("rename type", lambda w: w.type("moved")), ("rename click away", C((400, 540))),
    ("mouse back", C((400, 540), button="back")), ("mouse forward", C((400, 540), button="forward")),
    ("middle click folder", C("Pictures", button="middle")), ("click tab 2", C((330, 24))), ("middle click tab", C((330, 24), button="middle")),
    ("new tab button", C((284, 24))), ("tab right click", C((330, 24), button="right")), ("tab menu away", C((800, 560))), ("tab drag", D((330, 24), (100, 24))), ("tab close", K("ctrl+w")),
    ("overview", C((888, 76))), ("overview wait", S(500)), ("overview escape", K("esc")), ("window menu", C((936, 76))), ("window menu hover", O("Settings")), ("window menu away", C((400, 540))),
]
TWO = [
    ("drag start", seq(O("beta.txt"), lambda w: w.press(), O("Documents"), S(300))), ("drop", lambda w: w.release()), ("after move", S(800)), ("undo", K("ctrl+z")),
    ("ctrl drag", held("ctrl", D("beta.txt", "Documents"))), ("after copy", S(800)), ("undo copy", K("ctrl+z")),
    ("drag escape", seq(O("beta.txt"), lambda w: w.press(), O("Downloads"), S(200), K("esc"))), ("escape release", lambda w: w.release()),
    ("drag to nowhere", D("beta.txt", (800, 560))), ("drag to trash", D("beta.txt", "Trash")), ("after trash", S(800)), ("undo trash", K("ctrl+z")),
    ("drag folder to sidebar", D("Pictures", (120, 262))), ("after bookmark", S(300)),
    ("spring load", seq(O("gamma.md"), lambda w: w.press(), O("Documents"), S(1600))), ("spring drop", lambda w: w.release()), ("spring after", S(500)), ("home", K("alt+home")), ("undo spring", K("ctrl+z")),
    ("drag two", seq(C("alpha.txt"), held("ctrl", C("delta.log")), D("delta.log", "Downloads"))), ("after two", S(800)), ("undo two", K("ctrl+z")),
    ("drag to tab", seq(K("ctrl+t"), O("alpha.txt"), lambda w: w.press(), O((100, 24)), S(1500))), ("tab drop", lambda w: w.release()), ("close tab", K("esc", "ctrl+w")),
    ("preview split", D((706, 300), (640, 300))), ("preview split back", D((640, 300), (706, 300))), ("sidebar split", D((238, 500), (300, 500))),
    ("breadcrumb", C("Home", nth=1)), ("path empty click", C((500, 76))), ("path away", C((400, 540))),
    ("search click", C((720, 76))), ("search away", C((400, 540))), ("image", seq(C("Pictures", times=2, nth=-1), S(400))), ("select shot", C("shot-1.png")), ("open preview", C("shot-1.png", times=2)), ("preview wheel", seq(O((480, 300)), lambda w: w.say("wheel -3"))), ("preview drag", D((480, 300), (400, 250))), ("preview close", K("esc")),
]
THREE = [
    ("open Many", C("Many", times=2)), ("wheel", seq(O((450, 400)), lambda w: w.say("wheel 1"))), ("wheel 5", lambda w: [(w.say("wheel 1"), w.say("sleep 20")) for _ in range(5)]),
    ("wheel up", lambda w: w.say("wheel -2")), ("wheel top", lambda w: w.say("wheel -20")), ("ctrl wheel", held("ctrl", lambda w: w.say("wheel -1"))), ("ctrl wheel back", held("ctrl", lambda w: w.say("wheel 1"))),
    ("finger", lambda w: [(w.say("finger 0 10"), w.say("sleep 16")) for _ in range(20)]), ("hold still", S(200)), ("lift", lambda w: w.say("lift")), ("finger up", lambda w: [(w.say("finger 0 -40"), w.say("sleep 16")) for _ in range(20)]), ("lift 2", lambda w: w.say("lift")),
    ("scroll bar hover", O((680, 200))), ("scroll bar drag", D((680, 180), (680, 350))), ("scroll bar track", C((680, 540))), ("click row", C((400, 300))), ("shift click far", seq(lambda w: w.say("wheel 3"), S(300), held("shift", C((400, 400))))),
    ("grid", C((520, 600))), ("grid wheel", seq(O((450, 400)), lambda w: w.say("wheel 3"))), ("grid click", C((330, 300))), ("grid band", D((690, 540), (420, 300))), ("grid drag autoscroll", seq(O((330, 300)), lambda w: w.press(), O((330, 556)), S(1200))), ("autoscroll end", seq(K("esc"), lambda w: w.release())),
    ("columns", C((620, 600))), ("columns click", C((330, 300))), ("list", C((570, 600))), ("sort menu", C((468, 600))), ("sort menu pick", C("Size", nth=-1)), ("sort away", K("esc")), ("hidden button", C((672, 600))), 
    ("settings", K("ctrl+,")), ("appearance", C("Appearance")), ("settings wheel", seq(O((560, 400)), lambda w: w.say("wheel 3"))), ("settings wheel end", lambda w: w.say("wheel 40")), ("settings scroll back", lambda w: w.say("wheel -60")),
    ("behaviour", C("Behaviour")), ("general", C("General")), ("toggle", C((890, 565))), ("dropdown", C((806, 273))), ("dropdown away", C((500, 60))), ("dropdown again", C((806, 273))), ("dropdown down", K("down")), ("dropdown enter", K("enter")),
    ("segment", C("Quit")), ("settings close button", C((936, 35))),
]
NAMES = [n for n, _ in THREE]
PARTS = {"a": ONE, "b": TWO, "c": THREE[:26], "settings": [("home", K("alt+home")), *THREE[NAMES.index("settings"):]],
         "many": [("open Many", C("Many", times=2)), *THREE[26:35]]}
