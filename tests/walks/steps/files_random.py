from random_steps import Seeds, S
APP = "files"
KEYS = """tab shift+tab up down left right home end pgup pgdown enter space backspace delete f2 f3 f6 f9 ctrl+a ctrl+c ctrl+x ctrl+v ctrl+z ctrl+shift+z ctrl+1 ctrl+2 ctrl+3 ctrl+t ctrl+w
    ctrl+tab ctrl+f ctrl+l ctrl+h ctrl+shift+n ctrl+i ctrl+, alt+up alt+left alt+home shift+down shift+up menu ctrl+= ctrl+- ctrl+b""".split()
PARTS = Seeds(KEYS, ["a", "be", "item-1", "new name", "Do"], [("wait", S(500))])
