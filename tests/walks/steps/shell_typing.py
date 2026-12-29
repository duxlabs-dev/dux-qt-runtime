from random_typing import *
from shell_lib import ipc
APP = "shell"
PARTS = Typing({"notepad": (seq(S(2500), ipc("notepad", "open"), S(1200)), True), "launcher": (seq(S(2500), ipc("spotlight", "open"), S(1200)), False)})
