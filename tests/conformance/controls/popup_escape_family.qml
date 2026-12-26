import QtQuick
import QtQuick.Controls.Basic

// Which Escape is first while a popup is open: its own, or a shortcut of the window, an item or another window.
Window {
    id: win
    visible: true; width: 300; height: 200
    property string which: ""
    // Qt loses the key after the first popup that Escape closes, so the first round has only one.
    property var input: ["wait 60", "call inItem", "key Escape", "call inWindow", "key Escape", "key Escape", "call inItem", "key Escape", "key Escape", "call inChild", "key Escape", "key Escape",
                         "call modalWindow", "key Escape", "key Escape", "call modalChild", "key Escape", "key Escape", "call both", "key Escape", "key Escape", "key Escape",
                         "call inside", "key Escape", "key Escape", "call everywhere", "key Escape", "key Escape"]
    component Heard: Shortcut {
        required property string name
        sequence: "Escape"
        enabled: win.which.includes(name)
        onActivated: console.log(name)
        onActivatedAmbiguously: console.log(name, "ambiguous")
    }
    Heard { name: "window" }
    Item { focus: true; Keys.onEscapePressed: console.log("key"); Heard { name: "item" } }
    Heard { name: "app"; context: Qt.ApplicationShortcut }
    Window { visible: true; width: 50; height: 50; Heard { name: "child" } }
    Popup {
        id: p
        focus: true; enter: Transition {} exit: Transition {}
        onClosed: console.log("closed")
        contentItem: Item { Heard { name: "popup" } }
    }
    function start(names, modal) {
        p.close()
        console.log("-", names, modal)
        which = names
        p.modal = modal
        p.open()
        win.requestActivate()
    }
    function inWindow() { start("window", false) }
    function inItem() { start("item", false) }
    function inChild() { start("child", false) }
    function modalWindow() { start("window", true) }
    function modalChild() { start("child", true) }
    function both() { start("window child", true) }
    function inside() { start("popup", false) }
    function everywhere() { start("app", false) }
}
