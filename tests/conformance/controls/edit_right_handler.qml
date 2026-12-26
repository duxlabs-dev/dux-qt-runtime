import QtQuick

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
        TextEdit {
            width: 100
            height: 40
            text: 'hello'
            onActiveFocusChanged: console.log('focus', activeFocus)
            onSelectedTextChanged: console.log('sel', selectedText)
            HoverHandler {}
        }
    }
}
