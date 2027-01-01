// The shell's own window for one a worker means to stand among the user's windows. The worker's is as large as this one
// is, once this one is shown.
import QtQuick
import Quickshell
import Quickshell.Sandbox

FloatingWindow {
    property alias content: surface

    color: "transparent"

    SandboxSurface {
        id: surface

        anchors.fill: parent
        fill: true
        focus: true
    }
}
