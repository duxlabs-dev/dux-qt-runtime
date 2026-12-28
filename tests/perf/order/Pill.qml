import QtQuick
import QtQuick.Controls

// A button that answers to the pointer and the keyboard.
Rectangle {
    id: root
    property alias text: label.text
    property string icon
    property bool chosen
    signal clicked()

    enum Look { Plain, Raised, Chosen }
    readonly property int look: chosen ? Pill.Chosen : text ? Pill.Raised : Pill.Plain
    Accessible.role: Accessible.Button
    Accessible.name: text
    Accessible.onPressAction: clicked()

    implicitWidth: content.implicitWidth + 24
    implicitHeight: 36
    radius: area.pressed ? 8 : height / 2
    color: look === Pill.Chosen ? Colors.accent : Colors.raised
    activeFocusOnTab: true
    border { width: activeFocus ? 2 : 0; color: Colors.accent }
    Keys.onReturnPressed: clicked()
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Space && !(event.modifiers & Qt.ControlModifier)) {
            clicked()
            event.accepted = true
        }
    }
    Behavior on radius { NumberAnimation { duration: Colors.quick; easing.type: Easing.OutCubic } }
    Behavior on color { ColorAnimation { duration: Colors.quick } }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        color: Colors.ink
        opacity: area.pressed ? 0.12 : area.containsMouse ? 0.08 : 0
        Behavior on opacity { NumberAnimation { duration: Colors.quick } }
    }
    Row {
        id: content
        anchors.centerIn: parent
        spacing: 6
        Icon { text: root.icon; visible: root.icon; size: 18; filled: root.chosen }
        Text {
            id: label
            color: root.chosen ? Colors.surface : Colors.ink
            font { family: Colors.face; pixelSize: 13; weight: Font.Medium }
        }
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: root.clicked()
    }
    ToolTip.visible: area.containsMouse && root.icon
    ToolTip.text: root.text
    ToolTip.delay: 100
}
