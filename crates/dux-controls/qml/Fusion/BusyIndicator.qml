import QtQuick
import QtQuick.Shapes
import Dux.Controls.Parts
import QtQuick.Templates as T

T.BusyIndicator {
    id: control
    padding: 6
    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    contentItem: Item {
        implicitWidth: 28
        implicitHeight: 28
        visible: control.running
        Shape {
            id: wheel
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            readonly property real outer: Math.max(0, Math.min(width, height) / 2 - 1)
            ShapePath {
                strokeWidth: -1
                fillRule: ShapePath.OddEvenFill
                fillGradient: ConicalGradient {
                    centerX: wheel.width / 2
                    centerY: wheel.height / 2
                    GradientStop { position: 0; color: control.palette.text }
                    GradientStop { position: 1; color: "transparent" }
                }
                PathAngleArc {
                    centerX: wheel.width / 2; centerY: wheel.height / 2
                    radiusX: wheel.outer; radiusY: radiusX
                    sweepAngle: 360
                }
                PathAngleArc {
                    centerX: wheel.width / 2; centerY: wheel.height / 2
                    radiusX: Math.max(0, wheel.outer - 4); radiusY: radiusX
                    sweepAngle: 360
                }
            }
            RotationAnimation on rotation {
                running: control.running && control.visible && !(control.Window.window ? control.Window.visibility === Window.Hidden : Sight.isUnopened(control))
                from: 0
                to: 360
                duration: 1000
                loops: Animation.Infinite
            }
        }
    }
}
