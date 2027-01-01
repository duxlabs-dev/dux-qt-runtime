import QtQuick
import QtQuick.Controls.Basic

// A popup declared in a window is in what the header leaves of it.
ApplicationWindow {
    id: win
    width: 300; height: 200
    visible: true
    header: Item { implicitHeight: 40 }

    Popup { id: p; y: 0; width: 50; height: 20; popupType: Popup.Item }
    Dialog { id: d; anchors.centerIn: win.contentItem; width: 60; height: 40; popupType: Popup.Item }
    property Popup held: Popup { }
    Component { id: more; Popup { } }
    Item { id: other }

    function name(o) {
        return o === win.contentItem ? "contentItem" : o === win.contentItem.parent ? "its parent" : o === Overlay.overlay ? "overlay" : String(o).split("(")[0]
    }
    function at(o) { const a = o.contentItem.mapToItem(null, -o.leftPadding, -o.topPadding); return [a.x, a.y].join() }
    Component.onCompleted: {
        console.log("declared", name(p.parent), name(d.parent), name(held.parent))
        p.open()
        d.open()
    }
    Timer {
        interval: 400; running: true
        onTriggered: {
            console.log("open at", at(p), at(d))
            p.parent = other
            console.log("moved", p.parent === other)
            p.parent = undefined
            console.log("reset", name(p.parent))
            const o = more.createObject(null)
            win.contentData.push(o)
            console.log("pushed", name(o.parent), win.contentData.length)
            console.log("made for it", name(more.createObject(win).parent))
            Qt.quit()
        }
    }
}
