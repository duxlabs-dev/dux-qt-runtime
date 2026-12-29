from random_typing import *
APP = "files"
PARTS = Typing({"search": (seq(S(500), K("ctrl+f"), S(500)), False), "rename": (seq(S(500), C("alpha.txt"), K("f2"), S(400), K("ctrl+a")), False)})
