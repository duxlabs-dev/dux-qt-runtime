import QtQuick
import Quickshell
import ".." as Perf

ShellRoot {
    FloatingWindow {
        implicitWidth: 1910
        implicitHeight: 1140
        Perf.List { id: rows; still: true }
        MouseArea {
            anchors.fill: parent
            onWheel: event => {
                rows.contentY -= event.pixelDelta.y
                event.accepted = true
            }
        }
    }
}
