import QtQuick
import QtQuick.Controls.Basic

// A menu and the one it opened fade together: the focus goes back to what had it before both.
Window {
    id: win
    width: 300; height: 300; visible: true
    function who() { let i = activeFocusItem; return i === null ? "none" : i.objectName !== "" ? i.objectName : i === win.contentItem ? "content" : "other" }
    function say(what) { console.log(what, who()) }
    Row {
        Button { id: button; objectName: "button"; width: 80; focusPolicy: Qt.StrongFocus }
    }
    Transition { id: fade; NumberAnimation { property: "opacity"; to: 0; duration: 60 } }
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
    Menu_ { id: first; name: "first"; x: 20; y: 60; modal: true; exit: fade }
    Menu_ { id: second; name: "second"; x: 120; y: 60; above: first; exit: fade }
    function both(from, inRow) {
        from.forceActiveFocus(); first.open()
        if (inRow) first.row.forceActiveFocus()
        second.open(); say("open")
    }
    Component.onCompleted: Qt.callLater(run)
    property int step
    function run() {
        switch (step++) {
        case 0: both(button, false); second.close(); say("child closes both"); break
        case 1: say("then"); both(button, true); second.close(); say("from a row"); break
        case 2: say("then"); second.together = false; first.below = second; both(button, true); first.close(); say("parent closes both"); break
        case 3: say("then"); Qt.quit(); return
        }
        later.start()
    }
    Timer { id: later; interval: 250; onTriggered: win.run() }
}
