import QtQuick
import QtQuick.Templates as T

Window {
    visible: true; width: 250; height: 120
    property var input: ["click 40 30", "key Space", "press 25 25", "move 210 80", "release 210 80"]
    T.CheckBox {
        id: button; width: 100; height: 50
        focusPolicy: Qt.StrongFocus
        onPressed: console.log("press", pressed, down)
        onClicked: console.log("clicked", checked)
        onCanceled: console.log("canceled", pressed)
        onReleased: console.log("release", pressed, checked)
    }
}
