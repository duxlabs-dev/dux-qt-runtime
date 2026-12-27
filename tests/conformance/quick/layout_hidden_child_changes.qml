import QtQuick
import QtQuick.Layouts
import QtQuick.Window
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    function show(t, l) { console.log(t, l.implicitWidth, Array.from(l.children).map(c => [c.x, c.y, c.width, c.visible].join(",")).join(" | ")) }
    RowLayout { id: a; B { visible: false } B {} B {} }
    RowLayout { id: b; B { visible: false } B {} B {} }
    RowLayout { id: c; B { visible: false } B {} B {} }
    RowLayout { id: d; B {} B {} B {} }
    RowLayout { id: e; B { visible: false } B {} B {} }
    GridLayout { id: f; B { visible: false } B {} B {} }
    RowLayout { id: g; B { visible: false } B {} B {} }
    StackLayout { id: h; B { } B {} B {} }
    RowLayout { id: k; B { visible: false } B {} B {} }
    Item { id: other }
    Timer { interval: 60; running: true; onTriggered: {
        for (const l of [a, b, c, d, e, f, g, h, k]) l.children[1].x = 5;
        a.children[0].destroy();
        b.children[0].parent = other;
        d.children[2].visible = false;
        e.children[0].implicitWidth = 50;
        f.children[0].destroy();
        g.children[0].Layout.preferredWidth = 7;
        h.children[2].destroy();
        k.children[0].implicitHeight = 7; k.children[0].width = 9;
        late.start() } }
    Timer { id: late; interval: 60; onTriggered: {
        show("destroy", a); show("reparent", b); show("nothing", c); show("hide", d); show("implicit", e); show("grid", f); show("attached", g); show("stack", h); show("height", k);
        Qt.quit() } }
}
