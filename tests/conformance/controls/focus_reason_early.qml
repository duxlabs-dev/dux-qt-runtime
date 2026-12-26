import QtQuick
import QtQuick.Controls.Basic

// Whoever hears of a new focus already sees its reason.
Window {
    id: win
    visible: true; width: 200; height: 200
    property var input: ["wait 60", "key Tab", "key Tab", "click 20 100", "call other", "call shortcut", "key Backtab shift", "click 20 20", "call away"]
    function say(what, b) { console.log(what, b.text ?? b, b.activeFocus, b.focusReason, b.visualFocus) }
    onActiveFocusItemChanged: if (activeFocusItem?.text) say("window", activeFocusItem)
    component B: Button {
        width: 100; height: 40; focusPolicy: Qt.StrongFocus
        onActiveFocusChanged: win.say("active", this)
        onFocusReasonChanged: win.say("reason", this)
        onVisualFocusChanged: win.say("visual", this)
        onFocusChanged: win.say("focus", this)
    }
    function other() { console.log("other"); one.forceActiveFocus() }
    function shortcut() { console.log("shortcut"); two.forceActiveFocus(Qt.ShortcutFocusReason) }
    function away() { console.log("away"); two.focus = false }
    Column {
        B { id: one; text: "one" }
        B { id: two; text: "two" }
        B { text: "three" }
        TextField { width: 100; text: "field"; onActiveFocusChanged: console.log("field", activeFocus, focusReason) }
    }
}
