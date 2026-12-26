import QtQuick
import QtQuick.Controls.Basic

Window {
    id: win
    visible: true; width: 400; height: 300
    property var input: ["call run"]
    component P: Popup { padding: 0; enter: Transition {} exit: Transition {} }

    Item {
        id: outer; x: 30; y: 20; width: 200; height: 100; clip: true; opacity: 0.5
        Item {
            id: host; x: 10; y: 5; width: 100; height: 30
            P { id: plain; x: 4; y: 32; width: 150; height: 90; contentItem: Item { id: inside } }
            P { id: modal; width: 60; height: 40; modal: true; anchors.centerIn: Overlay.overlay; contentItem: Item { id: modalInside } }
            P { id: centred; width: 60; height: 40; anchors.centerIn: parent; contentItem: Item { id: centredInside } }
            P { id: wide; margins: 10; contentItem: Item { id: wideInside; implicitWidth: 900; implicitHeight: 20 } }
            P { id: big; margins: 5; width: 500; height: 20; contentItem: Item { id: bigInside } }
            P { id: far; x: 380; y: 290; rightMargin: 0; contentItem: Item { id: farInside; implicitWidth: 80; implicitHeight: 20 } }
            ToolTip { id: tip; text: "a tip"; padding: 0; contentItem: Item { id: tipInside; implicitWidth: 40; implicitHeight: 10 } }
        }
        Item { id: later; y: 40; width: 200; height: 60 }
    }

    function where(what, p, i) {
        const at = i.mapToItem(null, 0, 0)
        console.log(what, p.x, p.y, p.width, p.height, "at", at.x, at.y, i.width, i.height, "visible", p.visible, i.Window.window === win)
    }
    function layer(what) {
        const o = win.Overlay.overlay
        console.log(what, o.visible, o.children.length, host.children.length, outer.childrenRect.height)
    }
    function run() {
        layer("closed")
        where("closed", plain, inside)
        plain.open()
        where("open", plain, inside)
        layer("open")
        host.x = 40
        outer.y = 60
        where("moved", plain, inside)
        plain.x = 20
        where("x", plain, inside)
        plain.parent = later
        where("parent", plain, inside)
        plain.close()
        where("closed", plain, inside)
        modal.open()
        where("modal", modal, modalInside)
        layer("modal")
        modal.dim = false
        layer("not dim")
        modal.close()
        layer("none")
        centred.open()
        where("centred", centred, centredInside)
        centred.close()
        wide.open()
        where("wide", wide, wideInside)
        wide.close()
        big.open()
        where("big", big, bigInside)
        big.close()
        far.open()
        where("far", far, farInside)
        far.close()
        tip.visible = true
        where("tip", tip, tipInside)
        tip.visible = false
        outer.visible = false
        plain.visible = true
        where("parent hidden", plain, inside)
        plain.visible = false
        where("closed", plain, inside)
        Qt.quit()
    }
}
