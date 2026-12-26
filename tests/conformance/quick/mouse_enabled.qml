import QtQuick

Window {
    id: win
    visible: true; width: 200; height: 100
    property var input: ["press 10 10", "call off", "release", "click 10 10", "call on", "click 10 10", "press 10 10", "call hide", "release", "call show", "click 10 10"]
    function off() { a.enabled = false; console.log("off", a.pressed, a.enabled, child.enabled) }
    function on() { a.enabled = true }
    function hide() { a.visible = false; console.log("hidden", a.pressed) }
    function show() { a.visible = true }
    MouseArea {
        id: a; width: 100; height: 100
        onPressed: console.log("pressed")
        onReleased: console.log("released")
        onCanceled: console.log("canceled")
        onClicked: console.log("clicked")
        onPressedChanged: console.log("pressedChanged", pressed)
        Item { id: child }
    }
}
