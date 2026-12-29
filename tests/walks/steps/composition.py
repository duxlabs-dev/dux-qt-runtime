"""Edit a selected filename or a new event title, then unwind both undo groups."""
from moves import C, K, S, SAY, T, seq


def primary(w):
    w.a.copy("mid", "--primary")
    win = next(d for d in w.a.dump() if d['active'] and d['focus'] and 'cursor' in d['focus'])
    x, y, width, height = win['focus']['box']
    w.a.move(*w.point(win, x + width - 8, y + height / 2), 4)
    w.say("sleep 100")
    w.click(button="middle")


def check(action, text, cursor, composing=False, preedit="", selected="", undo=True, redo=False):
    def step(w):
        action(w)
        w.say("sleep 180")
        got = w.ask("""probes.filter(p => p.win && p.win.active && p.focusItem &&
            p.focusItem.cursorPosition !== undefined).map(p => {
                const f = p.focusItem;
                return [f.text, f.cursorPosition, f.inputMethodComposing, f.preeditText,
                        f.selectedText, f.canUndo, f.canRedo]
            })""".replace("\n", " "))
        expected = [[text, cursor, composing, preedit, selected, undo, redo]]
        if got != expected:
            raise AssertionError(f"expected {expected}, got {got}")
    return step


def edits(app):
    name = "alpha.txt" if app == "files" else ""
    start = seq(C(name), K("f2"), S(500), K("ctrl+a")) if name else seq(S(1900), K("c"), S(950))
    tail = "仮名 wordmidx"
    return [
        ("rename" if name else "title", check(start, name, len(name), selected=name, undo=False)),
        ("im on", SAY("im on")),
        ("empty preedit", check(SAY("preedit 0 "), name, len(name), selected=name, undo=False)),
        ("preedit", check(SAY("preedit 3 か"), "", 0, True, "か", undo=bool(name))),
        ("extend", check(SAY("preedit 6 かな"), "", 0, True, "かな", undo=bool(name))),
        ("commit", check(SAY("commit 仮名"), "仮名", 2, True)),
        ("im off", SAY("im off")),
        ("type", check(T(" word"), "仮名 word", 7, True)),
        ("middle paste", check(primary, "仮名 wordmid", 10)),
        ("suffix", check(T("x"), tail, len(tail))),
        ("home", check(K("home"), tail, 0)),
        ("delete at start", check(K("ctrl+backspace"), tail, 0)),
        ("prefix", check(T("AB"), "AB" + tail, 2)),
        ("undo prefix", check(K("ctrl+z"), tail, 0, redo=True)),
        ("undo edit", check(K("ctrl+z"), name, len(name), selected=name, undo=False, redo=True)),
    ]
