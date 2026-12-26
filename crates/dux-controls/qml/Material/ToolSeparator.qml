import QtQuick
import QtQuick.Controls.Material
import QtQuick.Templates as T

T.ToolSeparator {
    id: separator
    horizontalPadding: vertical ? 12 : 5
    verticalPadding: vertical ? 5 : 12
    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    contentItem: Rectangle {
        implicitWidth: separator.vertical ? 1 : 38
        implicitHeight: separator.vertical ? 38 : 1
        color: separator.Material.frameColor
    }
}
