import QtQuick
import QtQuick.Shapes
import QtQuick.Controls.Material
import Dux.Controls.Parts
import QtQuick.Templates as T

T.BusyIndicator {
    id: control
    padding: 6
    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    contentItem: Item {
        implicitWidth: 48
        implicitHeight: 48
        visible: control.running
        Shape {
            id: wheel
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                fillColor: "transparent"
                strokeColor: control.Material.accent
                strokeWidth: 4
                capStyle: ShapePath.FlatCap
                PathAngleArc {
                    centerX: wheel.width / 2
                    centerY: wheel.height / 2
                    radiusX: Math.max(0, Math.min(centerX, centerY) - 2)
                    radiusY: radiusX
                    startAngle: -90
                    sweepAngle: 90
                    SequentialAnimation on sweepAngle {
                        running: control.running && control.visible && !(control.Window.window ? control.Window.visibility === Window.Hidden : Sight.isUnopened(control))
                        loops: Animation.Infinite
                        NumberAnimation { from: 12; to: 284; duration: 660; easing.type: Easing.InOutQuad }
                        NumberAnimation { from: 284; to: 12; duration: 660; easing.type: Easing.InOutQuad }
                    }
                }
            }
            RotationAnimation on rotation {
                running: control.running && control.visible && !(control.Window.window ? control.Window.visibility === Window.Hidden : Sight.isUnopened(control))
                from: 0
                to: 360
                duration: 1100
                loops: Animation.Infinite
            }
        }
    }
}
