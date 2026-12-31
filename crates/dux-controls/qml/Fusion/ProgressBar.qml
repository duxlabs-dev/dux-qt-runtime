import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Templates as T

T.ProgressBar {
    id: progress
    implicitWidth: Math.max(implicitBackgroundWidth, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight, implicitContentHeight + topPadding + bottomPadding)
    background: Rectangle {
        implicitWidth: 120
        implicitHeight: 24
        color: progress.palette.base
        border.color: Fusion.outline(progress.palette)
        radius: 2
    }
    contentItem: Item {
        implicitWidth: 120
        implicitHeight: 24
        clip: progress.indeterminate
        Rectangle {
            id: bar
            width: parent.width * (progress.indeterminate ? 0.4 : progress.position)
            height: parent.height
            x: progress.mirrored ? parent.width - width : 0
            radius: 2
            border.color: Qt.darker(progress.palette.highlight, 1.4)
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.lighter(progress.palette.highlight, 1.2) }
                GradientStop { position: 1; color: progress.palette.highlight }
            }
            NumberAnimation on x {
                running: progress.indeterminate && progress.visible
                from: -bar.width
                to: progress.availableWidth
                duration: 1300
                loops: Animation.Infinite
            }
        }
    }
}
