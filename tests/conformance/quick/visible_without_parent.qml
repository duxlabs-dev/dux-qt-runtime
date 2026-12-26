import QtQuick
Item {
    id: root
    Item { id: a; property string n: "a"; onVisibleChanged: console.log(n, visible); Item { id: b; onVisibleChanged: console.log("b", visible) } }
    Item { id: hidden; visible: false; Item { id: c; onVisibleChanged: console.log("c", visible) } }
    Component { id: comp; Item {} }
    Component.onCompleted: {
        console.log(a.visible, b.visible, c.visible)
        a.parent = null
        console.log(a.visible, b.visible)
        a.parent = root
        console.log(a.visible, b.visible)
        c.parent = null
        console.log(c.visible)
        const made = comp.createObject(null)
        console.log(made.visible)
        made.visible = false; made.visible = true
        console.log(made.visible)
        a.visible = false; a.parent = null; a.visible = true
        console.log(a.visible, b.visible)
        Qt.quit()
    }
}
