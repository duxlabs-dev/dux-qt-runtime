import QtQuick

// A tap that is over before the list has told of its press.
Window {
    visible: true
    width: 200
    height: 200
    property var input: ["touch press 0 20 180", "wait 20", "touch release 0 20 180", "wait 20", "call next", "click 20 100", "wait 20"]
    function next() { console.log("with the mouse"); }
    ListView {
        width: 180
        height: 200
        model: 50
        pressDelay: 2000
        delegate: Rectangle {
            required property int index
            width: 180
            height: 40
            TapHandler { onTapped: console.log("tapped", index); onPressedChanged: console.log(index, pressed ? "pressed" : "up") }
        }
    }
}
