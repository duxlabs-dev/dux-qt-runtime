from moves import *
APP = "calendar"
M = ("wait", S(1500))
A = [M, ("right click day", C((664, 400), button="right")), ("esc", K("esc")), ("esc2", K("esc")), ("again", C((664, 400), button="right")), ("esc3", K("esc")), ("event", C("Review 1", button="right")), ("esc4", K("esc")), ("event2", C("Review 1", button="right")), ("away", C((664, 400))), ("day", C((664, 400), button="right")), ("esc5", K("esc"))]
B = [M, ("event", C("Review 1", button="right")), ("away", C((664, 400))), ("day", C((664, 400), button="right")), ("esc", K("esc")), ("esc2", K("esc")), ("range", D((310, 400), (664, 420))), ("range esc", K("esc")), ("range esc2", K("esc")), ("more", C(today_overflow)), ("more away", C((430, 620)))]
F = [M, ("range", D((310, 400), (664, 420))), ("range wait", S(500)), ("range esc", K("esc")), ("range esc2", K("esc")), ("dbl", C((548, 180), times=2)), ("dbl wait", S(900)), ("esc", K("esc")), ("esc wait", S(600)), ("esc2", K("esc")), ("dbl ev", C("Dentist 16", times=2)), ("ev wait", S(900)), ("ev esc", K("esc")), ("ev esc wait", S(600))]
PARTS = {"a": A, "b": B, "dialogs": F}
