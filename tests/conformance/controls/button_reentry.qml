import QtQuick
import QtQuick.Templates as T

Window {
    visible: true; width: 300; height: 200
    property var input: ["click 10 12", "click 10 12", "after 500", "press 30 20", "move 180 60", "call report", "move 50 30", "call report", "release 50 30", "call report"]
    T.CheckBox {
        id: button; width: 100; height: 50
        onDoubleClicked: console.log("double")
        onPressed: console.log("press",pressed,down)
        onReleased: console.log("release",pressed,checked)
        onClicked: console.log("click",checked)
        onCanceled: console.log("cancel")
    }
    function report() { console.log(button.pressed,button.down,button.pressX,button.pressY) }
}
