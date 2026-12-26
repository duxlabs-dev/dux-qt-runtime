import QtQuick
import QtQuick.Templates as T
T.ToolSeparator {
    id: root
    padding: vertical ? 6 : 2
    verticalPadding: vertical ? 2 : 6
    contentItem: Rectangle {
        implicitWidth: root.vertical ? 1 : 30
        implicitHeight: root.vertical ? 30 : 1
        color: Qt.styleHints.colorScheme === Qt.Dark ? root.palette.text : "#353637"
        opacity: 0.3
    }
    implicitWidth: contentItem.implicitWidth + leftPadding + rightPadding
    implicitHeight: contentItem.implicitHeight + topPadding + bottomPadding
}
