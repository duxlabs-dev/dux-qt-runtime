import QtQuick

// Buttons in a row that take each other's place under a resting mouse, as a question before deleting does.
Window {
    id: window
    width: 300; height: 100; visible: true
    property bool asks: false
    property var input: ["wait 50", "move 200 60", "move 250 20", "wait 200", "call show", "click 250 20", "wait 200", "call show", 
        "key Tab", "wait 200", "call show", "call answer", "wait 300", "call show", "move 251 20", "wait 200", "call show"]
    function answer() { asks = false }
    function show() { console.log("asks", asks, [edit, one, all, remove].map(b => b.name + " " + b.x + " " + b.visible + " " + b.containsMouse).join("; ")) }

    component Button: Rectangle {
        property string name
        readonly property alias containsMouse: area.containsMouse
        signal clicked
        width: 32; height: 32
        color: "steelblue"
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            onEntered: console.log(parent.name, "entered")
            onExited: console.log(parent.name, "exited")
            onClicked: parent.clicked()
        }
    }

    Rectangle { x: 280; y: 80; width: 10; height: 10; color: "red"; RotationAnimation on rotation { running: true; loops: Animation.Infinite; from: 0; to: 360; duration: 700 } }
    Row {
        anchors.right: parent.right
        anchors.rightMargin: 32
        y: 4
        spacing: 4
        Button { id: edit; name: "edit" }
        Button { id: one; name: "one"; width: 90; visible: window.asks }
        Button { id: all; name: "all"; width: 60; visible: window.asks }
        Button { id: remove; name: "remove"; visible: !window.asks; onClicked: window.asks = true }
    }
}
