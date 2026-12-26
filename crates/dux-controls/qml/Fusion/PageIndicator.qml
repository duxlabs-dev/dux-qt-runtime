import QtQuick
import QtQuick.Templates as T

T.PageIndicator {
    id: pages
    padding: 4
    spacing: 4
    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    contentItem: Row {
        spacing: pages.spacing
        Repeater {
            model: pages.count
            delegate: pages.delegate
        }
    }
    delegate: Rectangle {
        required property int index
        implicitWidth: 6
        implicitHeight: 6
        radius: width / 2
        color: pages.palette.windowText
        opacity: pages.currentIndex === index ? 0.5 : 0.235
    }
}
