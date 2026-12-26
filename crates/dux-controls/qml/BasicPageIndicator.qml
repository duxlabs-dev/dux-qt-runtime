import QtQuick
import QtQuick.Templates as T
T.PageIndicator {
    id: root
    padding: 6
    spacing: 6
    implicitWidth: contentItem.implicitWidth + leftPadding + rightPadding
    implicitHeight: contentItem.implicitHeight + topPadding + bottomPadding
    delegate: Rectangle {
        required property int index
        implicitWidth: 8
        implicitHeight: 8
        radius: 4
        color: Qt.styleHints.colorScheme === Qt.Dark ? root.palette.text : "#353637"
        opacity: root.currentIndex === index ? 1 : 0.45
    }
    contentItem: Row {
        spacing: root.spacing
        Repeater { model: root.count; delegate: root.delegate }
    }
}
