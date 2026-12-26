import QtQuick

Window {
    id: win
    property bool ready: false
    Component.onCompleted: ready = true
    width: 200; height: 100; visible: true
    property var input: ["call one", "call two", "call three", "call four", "call five", "call six"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    component One: Item { onFocusChanged: if (win.ready) console.log(objectName, "focus", focus); onActiveFocusChanged: console.log(objectName, "active", activeFocus) }
    contentItem.objectName: "content"
    FocusScope { id: s; objectName: "s"; focus: true; Item { id: holder; One { id: a; objectName: "a"; focus: true } } One { id: b; objectName: "b" } }
    FocusScope { id: t; objectName: "t" }
    FocusScope { id: u; objectName: "u"; One { id: c; objectName: "c"; focus: true } }
    function log() { console.log(s.focus, s.activeFocus, a.focus, a.activeFocus, t.focus, t.activeFocus, c.focus) }
    function one() { console.log("--one"); a.parent = t; log() }
    function two() { console.log("--two"); a.parent = u; log() }
    function three() { console.log("--three"); a.parent = null; a.focus = true; log(); a.parent = s; log() }
    function four() { console.log("--four"); a.parent = holder; holder.parent = null; log(); holder.parent = t; log() }
    function five() { console.log("--five"); t.focus = true; log(); t.parent = null; log(); t.parent = win.contentItem; log() }
    function six() { console.log("--six"); t.forceActiveFocus(); t.destroy() }
}
