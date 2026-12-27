import QtQuick

// A finally block runs after a throw, a return and neither, and so do the functions in it, with variables of their own.
Item {
    id: root
    function caught(q: var): var { try { q++ } finally { return (() => { try { q.x.y } catch (_) {} return q })() } }
    function nested(q: var): var { try { q++ } finally { return (() => { let a = 1; { let b = a + q; return b } })() } }
    function kept(q: var): var { try { q++ } finally { const g = z => { let a = z; return () => a++ + a }; return g(q)() } }
    function chosen(q: var): var { try { q++ } finally { return (() => { switch (q) { case 4: { const m = 9; return m } } })() } }
    function classes(q: var): var { try { q++ } finally { class C { m() { let a = q; return a + 1 } } return new C().m() } }
    function loops(q: var): var {
        const all = []
        for (const n of [1, 2, 3]) {
            try { if (n === 2) continue; if (n === 3) throw n } catch (e) { all.push("e" + e) } finally {
                all.push((() => { let s = ""; for (const k of [n, q]) { const t = k * 2; s += t } return s })())
            }
        }
        return all
    }
    function inner(q: var): var {
        try { return q } finally { root.after = () => { try { null.x } catch (e) { let n = q; return typeof e + n } finally { const last = [q].map(v => { let w = v; return w * 2 }); root.last = last[0] } } }
    }
    property var after
    property int last
    Component.onCompleted: {
        for (const f of [caught, nested, kept, chosen, classes, loops, inner]) console.log(JSON.stringify(f(3)))
        console.log(after(), last)
        Qt.quit()
    }
}
