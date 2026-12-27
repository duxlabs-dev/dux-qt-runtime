import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20 right", "wait 30", "move 24 24", "wait 30", "move 26 24", "wait 30", "release 26 24 right", "wait 30"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        T.TextField {
            width: 100
            height: 40
            text: 'hello'
            onPressed: e => console.log('field', e.button)
            onReleased: console.log('field released')
            onActiveFocusChanged: console.log('focus', activeFocus)
            onSelectedTextChanged: console.log('sel', selectedText)
            TapHandler {
                acceptedButtons: Qt.RightButton
                onPressedChanged: console.log("tap pressed", pressed)
                onTapped: console.log("menu")
            }
        }
    }
}
