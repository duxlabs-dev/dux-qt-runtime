import QtQuick

// `destroy()` works on what code made and on parts of an instance, not on what a view or a Loader made. Not even while it ends.
Window { id: win; width: 100; height: 100; visible: true
    property var made
    property var kid
    function attempt(what, o) { try { o.destroy(); console.log("  ", what, "ok") } catch (e) { console.log("  ", what, e.message) } }
    Component { id: outside; Item { property string name; Component.onDestruction: console.log("   outside", name) } }
    Component { id: self; Item { id: s; Component.onDestruction: { attempt("self made", s); attempt("self made again", s); s.destroy(5); console.log("   delayed") } } }
    Component { id: c; Item { id: r; width: 50; height: 50; Item { id: inner; Component.onDestruction: { attempt("row by inner", r); attempt("inner by inner", inner) } }
        property var guest: outside.createObject(r, { name: "guest" }) 
        Component.onCompleted: { attempt("row alive", r); attempt("inner alive", inner); self.createObject(r) }
        Component.onDestruction: { attempt("row", r); attempt("inner", inner); attempt("guest", guest); const m = outside.createObject(r, { name: "made" }); attempt("made", m); try { r.destroy(100); console.log("   delayed") } catch (e) { console.log("  ", e.message) } }
    } }
    Component { id: plain; Item { id: p; Component.onDestruction: attempt("plain", p) } }
    ListView { id: list; anchors.fill: parent; delegate: c }
    Repeater { id: rep; delegate: c }
    Loader { id: loader }
    Instantiator { id: inst; active: false; delegate: c }
    property var steps: [
        ["list", () => { list.model = 1 }, () => { list.model = 0 }],
        ["repeater", () => { rep.model = 1 }, () => { rep.model = 0 }],
        ["loader", () => { loader.sourceComponent = c }, () => { loader.sourceComponent = null }],
        ["instantiator", () => { inst.active = true }, () => { inst.active = false }],
        ["destroy", () => { made = c.createObject(win.contentItem) }, () => { attempt("made", made) }],
        ["destroy plain", () => { made = plain.createObject(win.contentItem) }, () => { attempt("made", made); attempt("made again", made) }],
    ]
    property int n: 0
    Timer { interval: 100; repeat: true; running: true; onTriggered: {
        const k = win.n >> 1; if (k === steps.length) return Qt.quit()
        const s = win.steps[k]; console.log(s[0], win.n & 1 ? "ends" : "made")
        s[1 + (win.n & 1)](); console.log("   -"); win.n++
    } }
}
