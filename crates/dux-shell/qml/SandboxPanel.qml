// The shell's own window for one a worker puts on the screen. The worker's goes inside as the one item.
import QtQuick
import Quickshell
import Quickshell.Sandbox

PanelWindow {
    property alias content: surface

    color: "transparent"

    SandboxSurface {
        id: surface

        anchors.fill: parent
        focus: true
    }
}
