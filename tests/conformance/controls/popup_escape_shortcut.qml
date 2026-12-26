import QtQuick
import QtQuick.Controls.Basic
Window {
    id: win
    visible: true; width: 300; height: 200
    property var input: ["call focused", "key Escape", "call report", "call unfocused", "key Escape", "call report", "key Escape", "call report", "call never", "key Escape", "call report", "call handled", "key Escape", "call report"]
    Shortcut { sequence: "Escape"; onActivated: console.log("shortcut") ; onActivatedAmbiguously: console.log("ambiguous") }
    Item { id: other; focus: true }
    Popup {
        id: p; enter: Transition {} exit: Transition {}
        contentItem: Item { implicitWidth: 40; implicitHeight: 40; Item { id: inner; property bool takes: false; Keys.onEscapePressed: e => { console.log("inner"); e.accepted = takes } } }
        onClosed: console.log("closed")
    }
    function report() { console.log(p.opened, inner.activeFocus, other.activeFocus) }
    function focused() { console.log("focused"); p.focus = true; p.open(); inner.forceActiveFocus(); report() }
    function unfocused() { console.log("unfocused"); p.focus = false; other.forceActiveFocus(); p.open(); report() }
    function never() { console.log("never"); p.focus = true; p.closePolicy = Popup.NoAutoClose; p.open(); inner.forceActiveFocus(); report() }
    function handled() { console.log("handled"); p.closePolicy = Popup.CloseOnEscape; inner.takes = true; p.open(); inner.forceActiveFocus(); report() }
}
