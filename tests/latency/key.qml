import QtQuick
import QtQuick.Templates as T

Buttons {
    property var before: ["press 100 520", "release 100 520"]
    property var steps: ["key a", "key b", "key c", "key Backspace", "key Backspace", "key Backspace"]
    T.TextField {
        y: 500
        width: 600
        height: 40
        padding: 8
        color: "#e6e0e9"
        font.pixelSize: 15
        text: "What is typed comes after this"
        background: Rectangle {
            radius: 8
            color: "#211f26"
            border.color: parent.activeFocus ? "#d0bcff" : "#49454f"
        }
    }
}
