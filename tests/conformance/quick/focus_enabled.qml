import QtQuick

Window {
    id: win
    property bool ready: false
    Component.onCompleted: ready = true
    width: 200; height: 100; visible: true
    property var input: ["call one", "call two", "call three", "call four", "call five", "call six", "call seven"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    contentItem.objectName: "content"
    component One: Item { onFocusChanged: if (win.ready) console.log(objectName, "focus", focus); onActiveFocusChanged: console.log(objectName, "active", activeFocus) }
    FocusScope { id: s; objectName: "s"; focus: true; One { id: a; objectName: "a"; focus: true } One { id: b; objectName: "b" } }
    function log() { console.log(s.focus, s.activeFocus, a.focus, a.activeFocus, b.focus, b.activeFocus) }
    function one() { console.log("--one"); a.enabled = false; log() }
    function two() { console.log("--two"); a.enabled = true; log() }
    function three() { console.log("--three"); a.enabled = false; a.forceActiveFocus(); log(); a.enabled = true; log() }
    function four() { console.log("--four"); s.enabled = false; log(); s.enabled = true; log() }
    function five() { console.log("--five"); s.visible = false; log(); b.forceActiveFocus(); log(); s.visible = true; log() }
    function six() { console.log("--six"); b.enabled = false; b.focus = false; log(); b.enabled = true; log() }
    function seven() { console.log("--seven"); a.forceActiveFocus(); a.destroy() }
}
