import QtQuick
import QtQuick.Controls.Basic
ApplicationWindow {
    id: win; visible: true; width: 260; height: 200
    property var input: ["call start","wait 160","call report","click 40 40","click 180 120"]
    Popup {
        id: pop; width: 100; height: 100; modal: false
        MouseArea { anchors.fill: parent; onClicked: console.log("popup") }
    }
    MouseArea { z: 2000000; anchors.fill: parent; onClicked: console.log("content") }
    function start() { pop.open() }
    function report() {
        let layer = win.Overlay.overlay
        console.log(layer.parent === win.contentItem.parent.parent, layer.parent.parent === win.contentItem.parent,win.contentItem.parent.z,layer.parent.z)
        console.log(layer.parent === win.contentItem, layer.parent === null, win.contentItem.parent === null, layer.z,win.contentItem.z)
        console.log(layer.parent === win.contentItem.parent,layer.z > win.contentItem.z, layer.visible)
    }
}
