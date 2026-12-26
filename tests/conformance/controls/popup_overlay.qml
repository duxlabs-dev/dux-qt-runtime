import QtQuick
import QtQuick.Controls.Basic

Window {
    id: win; visible: true; width: 300; height: 220
    property var input: ["call report","call start","call report","click 20 20","call report","click 225 155","call report"]
    Item { id:anchor; x: 30; y: 30; width: 80; height:80 }
    Popup {
        id: pop
        parent: Overlay.overlay
        width: 80; height: 40
        padding: 0; modal: true; dim: false; focus: true
        enter: Transition {}
        exit: Transition {}
        Overlay.onPressed: console.log("pressed")
        Overlay.onReleased: console.log("released")
        onClosed: console.log("closed")
    }
    function start() { pop.open() }
    function report() {
        let ov = anchor.Overlay.overlay
        console.log(ov === contentItem, ov === pop.parent, ov.parent === contentItem,ov.width,ov.height,ov.visible,pop.visible)
    }
}
