import QtQuick
import QtQuick.Controls.Basic

// A menu and the one it opened close together: the focus goes back to what had it before both.
Window {
    id: win
    width: 300; height: 300; visible: true
    function who() { let i = activeFocusItem; return i === null ? "none" : i.objectName !== "" ? i.objectName : i === win.contentItem ? "content" : "other" }
    function say(what) { console.log(what, who()) }
    Row {
        TextField { id: field; objectName: "field"; width: 80 }
        Button { id: button; objectName: "button"; width: 80; focusPolicy: Qt.StrongFocus }
    }
    component Menu_: Popup {
        property Popup above: null
        property string name
        property bool together: true
        width: 100; height: 100; padding: 0; focus: true
        contentItem: Item { objectName: name + " content"; focus: true; Item { id: row; objectName: name + " row" } }
        property alias row: row
        property Popup below: null
        onAboutToHide: { if (below) below.close(); if (above && together) above.close() }
        onClosed: win.say("  " + name + " closed")
    }
    Menu_ { id: first; name: "first"; x: 20; y: 60; modal: true }
    Menu_ { id: second; name: "second"; x: 120; y: 60; above: first }
    Menu_ { id: third; name: "third"; x: 180; y: 60; above: second }
    function both(from, inRow) {
        from.forceActiveFocus(); first.open()
        if (inRow) first.row.forceActiveFocus()
        second.open(); say("open")
    }
    Component.onCompleted: Qt.callLater(run)
    function run() {
        both(field, false); second.close(); say("child closes both")
        both(button, true); second.close(); say("from a row")
        both(field, true); third.open(); third.close(); say("three")
        both(button, true); first.close(); say("parent first"); second.close(); say("then the child")
        second.together = false
        both(field, true); second.close(); say("child alone"); first.close(); say("then the parent")
        first.below = second
        both(field, true); first.close(); say("parent closes both")
        Qt.callLater(Qt.quit)
    }
}
