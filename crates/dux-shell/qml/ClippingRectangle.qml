// Ported from dux-qt-runtime (LGPL-3.0-only).
pragma ComponentBehavior: Bound
import QtQuick
import Quickshell.Widgets

Item {
    id: root

    property bool contentUnderBorder: false
    property bool contentInsideBorder: !contentUnderBorder
    property alias antialiasing: outline.antialiasing
    property alias color: background.color
    property alias border: outline.border
    property alias radius: outline.radius
    property alias topLeftRadius: outline.topLeftRadius
    property alias topRightRadius: outline.topRightRadius
    property alias bottomLeftRadius: outline.bottomLeftRadius
    property alias bottomRightRadius: outline.bottomRightRadius
    default property alias data: content.data
    property alias children: content.children
    readonly property alias contentItem: content

    ClipArea {
        anchors.fill: parent
        clip: true
        shape: outline
        withinBorder: !root.contentUnderBorder

        Rectangle {
            id: background
            anchors.fill: parent
        }
        Item {
            id: content
            anchors.fill: parent
            anchors.margins: root.contentInsideBorder ? root.border.width : 0
        }
    }
    Rectangle {
        id: outline
        anchors.fill: parent
        color: "transparent"
        border.width: 0
        visible: false
    }
}
