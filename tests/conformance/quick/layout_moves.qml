import QtQuick
import QtQuick.Layouts
import QtQuick.Window
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    function show(t, l) { console.log(t, l.implicitWidth, Array.from(l.children).map(c => [c.x, c.y, c.width, c.visible].join(",")).join(" | ")) }
    RowLayout { id: a; B { } B {} B {} }
    RowLayout { id: b; B { } B {} B {} }
    GridLayout { id: c; B { } B {} B {} }
    StackLayout { id: d; B { } B {} B {} }
    RowLayout { RowLayout { id: e; B { } B {} B {} } }
    Item { id: f0; RowLayout { id: f; B { } B {} B {} } }
    Timer { interval: 60; running: true; onTriggered: {
        for (const l of [a, b, c, d, e, f]) l.children[0].x = 5;
        a.x = 7; show("at once", a); b.y = 7; c.x = 7; d.x = 7; e.parent.x = 7; f0.x = 9;
        show("at once", a);
        late.start() } }
    Timer { id: late; interval: 60; onTriggered: {
        show("x", a); show("y", b); show("grid", c); show("stack", d); show("outer", e); show("parent", f);
        Qt.quit() } }
}
