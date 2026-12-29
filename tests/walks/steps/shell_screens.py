from random_screens import Screens, SCREENS, S
from shell_touch import again
APP = "shell"
PARTS = Screens("tab shift+tab up down enter menu ctrl+f", ["te", "2+3"], [("wait", S(2500))], again)
