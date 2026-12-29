from moves import *
APP = "shell"
def ipc(*words):
    """As a key binding of the compositor does it. Only the sandbox's own instance is in its run folder."""
    def go(w):
        run = w.a.run
        with w.a.fixture_file(run / "ipc.in", "w") as f: f.write(" ".join(words) + "\n")
        with w.a.fixture_file(run / "ipc.out", "r") as f: said = f.read().strip()
        with w.a.fixture_file(run / "program.log", "a") as f: f.write(f"ipc {' '.join(words)}: {said[-300:]}\n")
        w.say("sleep 500")
    return go
go = lambda x, y, steps=6: (lambda w: (w.a.move(x, y, steps), w.say("sleep 40")))
