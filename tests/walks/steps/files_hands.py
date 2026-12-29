from random_keys import Hands, S
APP = "files"
OWN = """backspace delete shift+delete f2 f3 f6 f9 ctrl+c ctrl+x ctrl+v ctrl+z ctrl+shift+z ctrl+1 ctrl+2 ctrl+3 ctrl+t ctrl+w ctrl+tab ctrl+shift+tab ctrl+f ctrl+l ctrl+h ctrl+shift+n ctrl+i ctrl+,
    alt+up alt+left alt+right alt+home ctrl+= ctrl+- ctrl+b ctrl+space ctrl+down alt+down"""
PARTS = Hands(OWN, ["a", "be", "item-1", "Do", "new name", "zz", "p"], [("wait", S(500))])
