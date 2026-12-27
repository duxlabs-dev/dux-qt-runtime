// Changes a PathAngleArc 500 times and reads its bounds each time. Run with QT_QPA_PLATFORM=headless DUX_PROFILE_NO_DRAW=1,
// warm up with `ipc call arc open`, then count a second call with Callgrind on the UI thread.
import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Shapes
ShellRoot {
    PanelWindow {
        visible: true
        implicitWidth: 48; implicitHeight: 48
        Shape {
            id: shape
            anchors.fill: parent
            ShapePath {
                strokeWidth: 4
                PathAngleArc { id: arc; centerX: 24; centerY: 24; radiusX: 22; radiusY: 22; sweepAngle: 36 }
            }
        }
    }
    IpcHandler {
        target: "arc"
        function open(): real {
            let sum = 0
            for (let i = 0; i < 500; ++i) {
                arc.sweepAngle = 36 + (i % 278)
                sum += shape.boundingRect.height
            }
            return sum
        }
        function close(): void {}
    }
}
