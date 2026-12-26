import QtQuick

Window {
    width: 300; height: 300; visible: true
    property var input: ["press 10 10 right", "release 10 10 right", "press 10 60 right", "release 10 60 right", "call set", "press 10 10 right", "release 10 10 right"]
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onPressed: e => console.log("under", e.button) }
    MouseArea {
        id: held; width: 50; height: 50
        HoverHandler { id: hover }
        onPressed: e => console.log("held", e.button)
        onAcceptedButtonsChanged: console.log("accepts", acceptedButtons)
    }
    MouseArea { id: plain; y: 50; width: 50; height: 50; onPressed: e => console.log("plain", e.button) }
    function set() { console.log(held.acceptedButtons, plain.acceptedButtons); held.acceptedButtons = Qt.LeftButton; console.log(held.acceptedButtons) }
}
