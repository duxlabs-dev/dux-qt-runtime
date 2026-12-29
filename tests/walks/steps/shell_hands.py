from random_keys import Hands, S
from shell_touch import again
APP = "shell"
PARTS = Hands("backspace delete ctrl+a ctrl+f ctrl+z ctrl+c ctrl+v ctrl+tab ctrl+1 ctrl+2 alt+left alt+down ctrl+backspace ctrl+n ctrl+j ctrl+k", ["te", "dock", "2+3", "a b", "blue", "s"], [("wait", S(2500))], again)
