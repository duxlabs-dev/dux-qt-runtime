// compositor
import QtQuick
import Quickshell

// A window is always on a screen: one that is given none on the first, and later on the one it has.
ShellRoot {
    id: root
    function tell(when: string): void {
        console.log(when, none.screen?.name, unset.screen?.name, late.screen?.name, late.across)
    }
    PanelWindow { id: none; visible: false; screen: null }
    PanelWindow { id: unset; visible: false }
    PanelWindow {
        id: late
        property var wanted: null
        readonly property real across: screen?.width ?? width
        visible: false; screen: wanted
        anchors { top: true; left: true; right: true }
    }
    Component.onCompleted: tell("made")
    Timer { running: true; interval: 200; onTriggered: { late.wanted = Quickshell.screens[0]; late.visible = true; root.tell("shown") } }
    Timer { running: true; interval: 500; onTriggered: { late.wanted = null; root.tell("without"); Qt.quit() } }
}
