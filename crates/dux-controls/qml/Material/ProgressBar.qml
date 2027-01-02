import QtQuick
import QtQuick.Controls.Material
import Dux.Controls.Parts
import QtQuick.Templates as T

T.ProgressBar {
    id: progress
    implicitWidth: Math.max(implicitBackgroundWidth, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight, implicitContentHeight + topPadding + bottomPadding)
    background: Rectangle {
        implicitWidth: 200
        implicitHeight: 4
        color: progress.Material.accent
        opacity: 0.25
    }
    contentItem: Item {
        implicitHeight: 4
        clip: progress.indeterminate
        Rectangle {
            id: bar
            width: parent.width * (progress.indeterminate ? 0.35 : progress.position)
            height: parent.height
            // Of its way from one end to the other. The bar can get its size after the animation starts.
            property real way
            x: progress.indeterminate ? way * (parent.width + width) - width : progress.mirrored ? parent.width - width : 0
            color: progress.Material.accent
            NumberAnimation on way {
                running: progress.indeterminate && progress.visible && !(progress.Window.window ? progress.Window.visibility === Window.Hidden : Sight.isUnopened(progress))
                from: 0
                to: 1
                easing.type: Easing.InOutQuad
                duration: 1200
                loops: Animation.Infinite
            }
        }
    }
}
