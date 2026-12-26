import QtQuick
import QtQuick.Layouts
Window {
    id: root
    visible: true; width: 300; height: 200
    component P: RowLayout {
        id: p
        property alias kid: k
        height: 40
        Item { id: k; implicitWidth: 40; implicitHeight: 40; Layout.preferredWidth: 32; Layout.preferredHeight: 32 }
        Item { Layout.fillWidth: true; implicitWidth: 5; implicitHeight: 5 }
    }
    P { id: a; width: -16 }
    P { id: b; width: 0 }
    P { id: c; width: 100; height: 0 }
    P { id: d; width: 100; height: -5 }
    P { id: e; width: 10 }
    P { id: f; width: 100 }
    GridLayout { id: g; property alias kid: gk; width: -16; height: 40
        Item { id: gk; implicitWidth: 40; implicitHeight: 40; Layout.preferredWidth: 32; Layout.preferredHeight: 32 } }
    function s(o) { const k = o.kid; return [k.x, k.y, k.width, k.height, o.children[1]?.x, o.children[1]?.width, o.implicitWidth, o.implicitHeight].join() }
    function all(t) { console.log(t, [a, b, c, d, e, f, g].map(s).join(" | ")) }
    Component.onCompleted: all("done")
    Timer { interval: 150; running: true; onTriggered: { all("shown"); f.width = -10; e.width = 0; c.kid.Layout.preferredWidth = 20; b.kid.Layout.preferredWidth = 20 ; all("set") } }
    Timer { interval: 350; running: true; onTriggered: { all("later"); Qt.quit() } }
}
