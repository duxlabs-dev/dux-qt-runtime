from random_touch import Fingers, S, K, seq
APP, TOUCH = "calendar", True
PARTS = Fingers([("wait", S(1500))], lambda r: (lambda key: (f"view {key}", seq(K("esc", "esc", key), S(600))))(r.choice("dwma")))
