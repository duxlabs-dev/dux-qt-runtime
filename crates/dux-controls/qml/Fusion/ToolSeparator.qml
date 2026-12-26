import QtQuick
import QtQuick.Templates as T

T.ToolSeparator {
    id: separator
    padding: vertical ? 6 : 2
    horizontalPadding: padding
    verticalPadding: vertical ? 2 : 6
    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    contentItem: Rectangle {
        implicitWidth: separator.vertical ? 2 : 8
        implicitHeight: separator.vertical ? 8 : 2
        color: "#1f000000"
        Rectangle {
            x: separator.vertical ? 1 : 0
            y: separator.vertical ? 0 : 1
            width: parent.width - x
            height: parent.height - y
            color: "white"
        }
    }
}
