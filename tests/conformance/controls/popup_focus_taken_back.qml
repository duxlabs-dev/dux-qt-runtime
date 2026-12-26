import QtQuick
import QtQuick.Controls.Basic

// What takes the focus while a popup closes keeps it.
Window {
    id: win
    visible: true
    width: 300; height: 200
    property int fade: 0
    property var input: ["wait 30", "call outer", "wait 30", "call look", "call inner", "wait 30", "call look", "call leave", "call look", "wait 150", "call look", "call shut", "wait 150", "call look",
        "call slow", "call outer", "wait 150", "call inner", "wait 150", "call look", "call leave", "call look", "wait 150", "call look", "call shut", "wait 150", "call look",
        "call outer", "wait 150", "call inner", "wait 150", "call only", "wait 150", "call look", "call shut", "wait 150", "call look",
        "call inner", "wait 150", "call look", "call elsewhere", "call look", "wait 150", "call look"]
    function look() { console.log(activeFocusItem?.objectName || (activeFocusItem === contentItem ? "content" : activeFocusItem), a.focus, b.focus, row.focus, list.focus, menu.activeFocus, sub.activeFocus) }
    function slow() { console.log("slow"); fade = 80 }
    function outer() { console.log("outer"); a.forceActiveFocus(); menu.open(); row.forceActiveFocus() }
    function inner() { console.log("inner"); sub.open(); field.forceActiveFocus() }
    function leave() { console.log("leave"); sub.close(); list.forceActiveFocus() }
    function only() { console.log("only"); sub.close() }
    function shut() { console.log("shut"); menu.close() }
    function elsewhere() { console.log("elsewhere"); sub.close(); b.forceActiveFocus() }
    Item { id: a; objectName: "a"; focus: true }
    Item { id: b; objectName: "b" }
    component Fading: Popup {
        exit: Transition { NumberAnimation { property: "opacity"; to: 0; duration: win.fade } }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: win.fade } }
    }
    Fading {
        id: menu
        focus: true
        contentItem: Item { id: list; objectName: "list"; focus: true; Item { id: row; objectName: "row" } }
    }
    Fading { id: sub; x: 50; contentItem: Item { id: field; objectName: "field"; focus: true } }
}
