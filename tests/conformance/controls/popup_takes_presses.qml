// A press on an empty part of a popup is the popup's own.
import QtQuick
import QtQuick.Controls.Basic
Window { visible: true; width: 200; height: 200
    property var input: ["call o", "wait 30", "press 110 110", "wait 10", "release 110 110", "wait 30", "press 110 110 right", "wait 10", "release 110 110 right","wait 30", "touch press 1 110 110", "wait 10", "touch release 1 110 110", "wait 30"]
    function o() { p.open() }
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onPressed: m => console.log("behind", m.button) }
    Component.onCompleted: console.log("nothing follows")
    Popup { id: p; x: 80; y: 80; width: 60; height: 60 }
}
