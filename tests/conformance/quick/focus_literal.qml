import QtQuick

Window {
    id: win
    property bool ready: false
    width: 200; height: 100; visible: true
    property var input: ["call report"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    component One: Item { onFocusChanged: if (win.ready) console.log(objectName, "focus", focus); onActiveFocusChanged: console.log(objectName, "active", activeFocus) }
    One { objectName: "a"; id: a; focus: true }
    One { objectName: "b"; id: b; focus: true }
    One { objectName: "c"; id: c; property bool on: true; focus: on }
    function report() { console.log(a.focus, b.focus, c.focus) }
    Component.onCompleted: { report(); ready = true }
}
