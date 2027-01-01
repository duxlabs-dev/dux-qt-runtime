// The shell's own popup for a popup of a worker. The worker's goes inside as the one item.
import QtQuick
import Quickshell
import Quickshell.Sandbox

PopupWindow {
    property alias content: surface

    color: "transparent"
    implicitWidth: Math.max(1, surface.implicitWidth)
    implicitHeight: Math.max(1, surface.implicitHeight)
    visible: surface.mapped

    SandboxSurface {
        id: surface

        focus: true
    }
}
