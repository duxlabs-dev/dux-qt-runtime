import QtQuick

Rectangle {
    implicitWidth: 342
    implicitHeight: 40
    color: Library.background
    radius: 20
    border.width: field.activeFocus ? 1 : 0
    border.color: Library.accent
    Rectangle {
        x: 18; y: 12; width: 13; height: 13; radius: 7
        color: "transparent"
        border.width: 2
        border.color: Library.muted
        Rectangle { x: 10; y: 12; width: 7; height: 2; rotation: 45; color: Library.muted }
    }
    TextInput {
        id: field
        x: 46
        width: parent.width - 64
        anchors.verticalCenter: parent.verticalCenter
        activeFocusOnTab: true
        clip: true
        color: Library.ink
        font.pixelSize: 15
        Accessible.name: "Search your shelf"
        onTextChanged: Library.query = text
        Text {
            visible: !field.text && !field.activeFocus
            text: "Search your shelf"
            font: field.font
            color: Library.muted
        }
    }
}
