import QtQuick
import QtQuick.Controls.Fusion
import Dux.Controls.Parts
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
            // Of its way from one end to the other. The bar can get its size after the animation starts.
            property real way
            x: progress.indeterminate ? way * (parent.width + width) - width : progress.mirrored ? parent.width - width : 0
            radius: 2
            border.color: Qt.darker(progress.palette.highlight, 1.4)
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.lighter(progress.palette.highlight, 1.2) }
                GradientStop { position: 1; color: progress.palette.highlight }
            }
            NumberAnimation on way {
                running: progress.indeterminate && progress.visible && !(progress.Window.window ? progress.Window.visibility === Window.Hidden : Sight.isUnopened(progress))
                from: 0
                to: 1
                duration: 1300
                loops: Animation.Infinite
            }
        }
    }
}
