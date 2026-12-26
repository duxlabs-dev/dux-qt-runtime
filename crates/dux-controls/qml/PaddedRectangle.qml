import QtQuick
Item {
    id: root
    property real padding
    property real leftPadding: padding
    property real topPadding: padding
    property real rightPadding: padding
    property real bottomPadding: padding
    property alias color: fill.color
    property alias border: fill.border
    property alias radius: fill.radius
    property alias gradient: fill.gradient
    Rectangle {
        id: fill
        x: root.leftPadding; y: root.topPadding
        width: root.width - root.leftPadding - root.rightPadding
        height: root.height - root.topPadding - root.bottomPadding
    }
}
