from random_pad import Pad, S, K, C, seq
APP = "files"
VIEWS = [("many", seq(K("alt+home"), S(600), K("home"), S(500), C("Many", times=2), S(900))), ("home", seq(C("Home"), S(700))), *[(f"view {n}", seq(K(f"ctrl+{n}"), S(700))) for n in (1, 2, 3)], ("split", seq(K("f3"), S(800)))]
PARTS = Pad([("wait", S(500)), VIEWS[0]], lambda r: r.choice(VIEWS))
