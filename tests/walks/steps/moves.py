"""The words the walks are written in. Each gives a function of a Walker."""

K = lambda *c: (lambda w: w.keys(*c))
T = lambda t: (lambda w: w.type(t))
C = lambda t, **k: (lambda w: w.click(t, **k))
O = lambda t, **k: (lambda w: w.over(t, **k))
D = lambda a, b, **k: (lambda w: w.drag(a, b, **k))
S = lambda ms: (lambda w: w.say(f"sleep {ms}"))
SAY = lambda t: (lambda w: w.say(t))
P = lambda w: w.press()
R = lambda w: w.release()


def seq(*fs):
    def go(w):
        for f in fs: f(w)
    return go


def held(mod, f):
    def go(w):
        w.hold(mod)
        try: f(w)
        finally: w.let(mod)
    return go


def wheel(at, *notches): return seq(O(at), *[seq(SAY(f"wheel {n}"), S(90)) for n in notches])
def each(name, chord, n): return [(f"{name} {i}", K(chord)) for i in range(1, n + 1)]
def has(t): return lambda i: i["kind"] == "text" and t in str(i["text"])
typing = lambda i: i["kind"] == "field" and i.get("focus")
def carry(a, *through, steps=10, **how): return seq(O(a, **how), P, S(60), *[seq(O(t, steps=steps), S(250)) for t in through])


def by(target, dx, dy):
    """Takes hold of it and moves on by that much."""
    def go(w):
        x, y = w.find(target)
        w.a.move(x, y, 4), w.press(), w.a.move(x + dx, y + dy, 10), w.say("sleep 200")
    return go


def copied(text): return lambda w: w.a.copy(text)


def clipboard(w):
    held = w.a.client("wl-paste", "-n").decode()
    with w.a.fixture_file(w.a.run / "program.log", "a") as f: f.write(f"clipboard: {w.a.plain(held)!r}\n")
    return held

def today_overflow(item):
    # The six timed fixtures can share today's cell with other events.
    text = item.get("text", "")
    return text.startswith("+") and text.endswith(" more") and text[1:-5].isdigit() and int(text[1:-5]) >= 4
