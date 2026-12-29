from random_steps import Seeds, S
APP = "calendar"
KEYS = "tab shift+tab up down left right home end pgup pgdown enter space delete d w m a t s c g ctrl+5 ctrl+a ctrl+c ctrl+x ctrl+v ctrl+z ctrl+d ctrl+f ctrl+n ctrl+enter shift+right shift+down menu [ ] ctrl+,".split()
PARTS = Seeds(KEYS, ["rev", "Tea", "9:30", "24"], [("wait", S(1500))])
