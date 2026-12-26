import QtQuick

Window {
    id: win
    property bool ready: false
    Component.onCompleted: ready = true
    width: 200; height: 100; visible: true
    property var input: ["call one", "call two", "call three", "activate false", "activate", "call four"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    component One: Item { onFocusChanged: if (win.ready) console.log(objectName, "focus", focus); onActiveFocusChanged: console.log(objectName, "active", activeFocus) }
    component Scope: FocusScope { onFocusChanged: if (win.ready) console.log(objectName, "focus", focus); onActiveFocusChanged: console.log(objectName, "active", activeFocus) }
    Scope {
        objectName: "outer"; focus: true
        Scope { objectName: "inner"; focus: true; One { objectName: "deep"; id: deep; focus: true } }
        One { objectName: "side"; id: side }
    }
    Scope { objectName: "other"; id: other; One { objectName: "far"; id: far } }
    function one() { console.log("--one"); side.forceActiveFocus() }
    function two() { console.log("--two"); deep.forceActiveFocus() }
    function three() { console.log("--three"); far.forceActiveFocus() }
    function four() { console.log("--four"); far.focus = false }
}
