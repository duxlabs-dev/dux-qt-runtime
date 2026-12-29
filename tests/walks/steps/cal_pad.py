from random_pad import Pad, S, K, seq
APP = "calendar"
PARTS = Pad([("wait", S(1500))], lambda r: (lambda key: (f"view {key}", seq(K("esc", "esc", key), S(700))))(r.choice("dwma")))
