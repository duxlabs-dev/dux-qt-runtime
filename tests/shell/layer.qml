// compositor
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
ShellRoot {
    id: root
    property var snap: ({})
    PanelWindow {
        id: w
        visible: false
        WlrLayershell.keyboardFocus: WlrLayershell.None
        WlrLayershell.layer: WlrLayershell.Overlay
        exclusionMode: root.snap.x
        implicitWidth: root.snap.y
    }
    IpcHandler { id: h; target: "h" }
    Process { id: p }
    Timer { interval: 300; running: true; onTriggered: {
        console.log(w.WlrLayershell.keyboardFocus, w.WlrLayershell.layer, WlrLayershell.None, WlrLayershell.Overlay, WlrLayer.Overlay, w.exclusionMode, w.implicitWidth)
        console.log(h, p, Quickshell, w, Quickshell.screens[0], String(w.screen).length > 0, w.contentItem)
        for (const f of [() => p.nope(), () => Quickshell.nope(), () => { p.running = {} }, () => { p.stdout = h }, () => { w.implicitWidth = undefined }])
            try { f() } catch (e) { console.log(e) }
        Qt.quit()
    } }
}
