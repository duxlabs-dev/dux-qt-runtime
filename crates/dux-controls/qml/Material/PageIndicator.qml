import QtQuick
import QtQuick.Controls.Material
import QtQuick.Templates as T

T.PageIndicator {
    id: pages
    padding: 6
    spacing: 6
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
        implicitWidth: 8
        implicitHeight: 8
        radius: width / 2
        color: pages.Material.foreground
        opacity: pages.currentIndex === index ? 0.95 : 0.45
    }
}
