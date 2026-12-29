from random_steps import Seeds, S
from shell_lib import ipc
APP = "shell"
KEYS = "tab shift+tab up down left right home end pgup pgdown enter space backspace ctrl+a ctrl+f ctrl+z menu".split()


class Shell(Seeds):
    """Something opens again every eighth step."""
    def __missing__(self, seed):
        import random
        steps, r = super().__missing__(seed), random.Random(f"open {seed}")
        opens = [("settings", "open"), ("spotlight", "open"), ("control-center", "open"), ("dash", "open", "overview"), ("notepad", "open"), ("clipboard", "open"), ("notifications", "open"), ("settings", "openWith", "dock_appearance"), ("settings", "openWith", "motion")]
        for i in range(len(steps) - 4, 0, -8):
            words = r.choice(opens)
            steps.insert(i, (" ".join(words), lambda w, words=words: (ipc(*words)(w), w.say("sleep 700"))))
        return steps


PARTS = Shell(KEYS, ["te", "dock", "2+3", "a b"], [("wait", S(2500))])
