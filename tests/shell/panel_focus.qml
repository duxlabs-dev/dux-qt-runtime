// compositor: focus that code gives in a panel before its first frame.
import QtQuick
import Quickshell
import Quickshell.Wayland
ShellRoot {
    id: root
    function say(w) { console.log(w, "a", a.visible, fa.Window.active, fa.focus, fa.activeFocus, "b", b.visible, fb.Window.active, fb.focus, fb.activeFocus) }
    component Field: Rectangle {
        property alias input: t
        property alias inner: t
        width: 200; height: 40; color: t.activeFocus ? "yellow" : "gray"
        TextInput { id: t; anchors.fill: parent; onActiveFocusChanged: console.log("focus", parent.objectName, activeFocus) }
    }
    PanelWindow {
        id: a; visible: true; implicitWidth: 300; implicitHeight: 100; anchors.top: true
        WlrLayershell.keyboardFocus: WlrKeyboardFocus.OnDemand
        FocusScope { anchors.fill: parent; focus: true; Field { objectName: "a"; id: ra; property alias x2: ra.input } }
        property Item f: ra.input
    }
    property Item fa: a.f
    property Item fb: b.f
    PanelWindow {
        id: b; visible: false; implicitWidth: 300; implicitHeight: 100; anchors.bottom: true
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.keyboardFocus: WlrKeyboardFocus.OnDemand
        Rectangle { anchors.fill: parent; focus: true; FocusScope { anchors.fill: parent; Field { objectName: "b"; id: rb } } }
        property Item f: rb.input
    }
    Timer { running: true; interval: 500; onTriggered: { fa.forceActiveFocus(); say("1") } }
    Timer { running: true; interval: 900; onTriggered: { say("2"); b.visible = true; Qt.callLater(() => { fb.forceActiveFocus(); say("3") }) } }
    Timer { running: true; interval: 1500; onTriggered: { say("4"); Qt.quit() } }
}
