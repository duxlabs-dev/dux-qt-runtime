import QtQuick
import QtQuick.Controls.Basic

// A menu that is still closing when its window loses the keyboard: the focus is back where it was when the window
// gets it again.
Window {
    id: win
    width: 300; height: 300; visible: true
    property var input: ["call openSlow", "wait 60", "call closeSlow", "wait 20", "activate false", "wait 200", "call tell", "activate true", "wait 60", "call tell",
        "call openFast", "wait 60", "call tell", "activate false", "wait 30", "call closeFast", "wait 60", "call tell", "activate true", "wait 60", "call tell",
        "call openSlow", "wait 60", "activate false", "wait 30", "call closeSlow", "wait 200", "call tell", "activate true", "wait 60", "call tell"]
    function who() { const i = activeFocusItem; return i === null ? "none" : i === win.contentItem ? "content" : (i.objectName || "popup").toLowerCase() }
    function tell() { console.log(who(), scope.focus, slow.opened, fast.opened) }
    function openSlow() { scope.forceActiveFocus(); slow.open() }
    function closeSlow() { slow.close() }
    function openFast() { scope.forceActiveFocus(); fast.open() }
    function closeFast() { fast.close() }

    FocusScope { id: scope; objectName: "scope"; anchors.fill: parent; focus: true }
    Popup {
        id: slow
        focus: true; width: 100; height: 100
        exit: Transition { NumberAnimation { property: "opacity"; to: 0; duration: 100 } }
        onClosed: console.log("closed", win.who())
    }
    Popup { id: fast; focus: true; width: 100; height: 100; onClosed: console.log("fast closed", win.who()) }
}
