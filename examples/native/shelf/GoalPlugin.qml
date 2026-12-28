import QtQuick

Item {
    required property var library
    implicitWidth: 152
    implicitHeight: 40
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: "Log one minute"
    Accessible.onPressAction: logMinute()
    function logMinute() { library.minutes = (library.minutes + 1) % 31 }
    Keys.onReturnPressed: logMinute()
    Keys.onSpacePressed: logMinute()
    Text {
        text: "Daily goal"
        color: parent.activeFocus ? library.accent : library.ink
        font.pixelSize: 14
        font.bold: true
    }
    Text {
        anchors.right: parent.right
        text: library.minutes + "/30 min"
        color: library.muted
        font.pixelSize: 13
    }
    Rectangle {
        y: 27; width: parent.width; height: 6; radius: 3
        color: library.track
        Rectangle { width: parent.width * library.minutes / 30; height: 6; radius: 3; color: library.accent }
    }
    MouseArea { anchors.fill: parent; onClicked: parent.logMinute() }
}
