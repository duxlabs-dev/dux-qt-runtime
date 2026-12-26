import QtQuick
import QtQuick.Templates as T

Window {
    visible: true; width: 300; height: 200
    property var input: ["press 30 20", "wait 650", "release 30 20", "call report"]
    T.CheckBox {
        id: button; autoRepeat: true; autoRepeatDelay: 150; autoRepeatInterval: 200; width: 100; height: 50
        onDoubleClicked: console.log("double")
        onPressAndHold: console.log("held",pressed,checked)
        onPressed: console.log("press",pressed,down)
        onReleased: console.log("release",pressed,checked)
        onClicked: console.log("click",checked)
        onCanceled: console.log("cancel")
    }
    function report() { console.log(button.pressed,button.down,button.pressX,button.pressY) }
}
