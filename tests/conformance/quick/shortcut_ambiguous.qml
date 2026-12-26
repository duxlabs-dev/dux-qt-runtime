import QtQuick

Window {
    id: win
    visible: true; width: 120; height: 80
    property var input: ["key A ctrl", "key A ctrl", "key A ctrl", "key A ctrl", "call off", "key A ctrl", "call hide", "key B ctrl", "call app", "key B ctrl"]
    function off() { two.enabled = false; console.log("off") }
    function hide() { holder.visible = false; console.log("hide") }
    function app() { holder.visible = true; holder.enabled = false; console.log("disabled holder") }
    Shortcut { id: one; sequence: "Ctrl+A"; onActivated: console.log("one"); onActivatedAmbiguously: console.log("one ambiguous") }
    Shortcut { id: two; sequence: "Ctrl+A"; onActivated: console.log("two"); onActivatedAmbiguously: console.log("two ambiguous") }
    Item { id: holder; Shortcut { sequence: "Ctrl+B"; onActivated: console.log("held") } }
}
