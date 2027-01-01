import QtQuick
import Dux.Controls.Parts
import QtQuick.Templates as T
T.Control {
    id: root
    property bool running: true
    padding: 6
    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    contentItem: Item {
        implicitWidth: 48
        implicitHeight: 48
        visible: root.running
        Rectangle {
            x: parent.width * 0.4
            width: parent.width * 0.2
            height: width
            radius: width / 2
            color: "#0066cc"
        }
        RotationAnimation on rotation {
            running: root.running && root.visible && !(root.Window.window ? root.Window.visibility === Window.Hidden : Sight.isUnopened(root))
            from: 0
            to: 360
            duration: 850
            loops: Animation.Infinite
        }
    }
}
