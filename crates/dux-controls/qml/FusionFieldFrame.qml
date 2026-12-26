import QtQuick
import QtQuick.Controls.Fusion

Rectangle {
    required property Item field
    implicitWidth: 120
    implicitHeight: 24
    radius: 2
    color: field.palette.base
    border.color: field.activeFocus ? Fusion.highlightedOutline(field.palette) : Fusion.outline(field.palette)
    border.width: field.activeFocus ? 2 : 1
    Rectangle {
        x: 2; y: 1
        width: Math.max(0, parent.width - 4)
        height: 1
        color: Fusion.topShadow
    }
}
