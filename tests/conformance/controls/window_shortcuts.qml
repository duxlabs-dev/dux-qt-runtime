import QtQuick
import QtQuick.Controls.Basic

// With Controls, a shortcut is heard while any window of its family has the keyboard.
Window {
    id: root
    width: 100; height: 100; visible: true
    property var input: ["call focusRoot", "wait 60", "key 1", "key 2", "key 3", "key 4", "key 5", "key 6", "key 7", "key 8", "key 9",
                         "call focusChild", "wait 60", "key 1", "key 2", "key 3", "key 4", "key 5", "key 6", "key 7", "key 8", "key 9",
                         "call focusDeep", "wait 60", "key 1", "key 2", "key 3", "key 4", "key 5", "key 6", "key 7", "key 8", "key 9",
                         "call focusAlone", "wait 60", "key 1", "key 2", "key 3", "key 4", "key 5", "key 6", "key 7", "key 8", "key 9"]
    function focusRoot() { console.log("root"); root.requestActivate() }
    function focusChild() { console.log("child"); child.requestActivate() }
    function focusDeep() { console.log("deep"); deep.requestActivate() }
    function focusAlone() { console.log("alone"); alone.requestActivate() }
    component Heard: Shortcut {
        required property string name
        onActivated: console.log(" ", sequence, name)
    }
    Heard { sequence: "1"; name: "root" }
    Window {
        id: child
        width: 50; height: 50; visible: true
        Heard { sequence: "2"; name: "child" }
        Window {
            id: deep
            width: 50; height: 50; visible: true
            Item { Heard { sequence: "3"; name: "deep" } }
        }
    }
    Window {
        width: 50; height: 50; visible: true
        Heard { sequence: "4"; name: "second" }
    }
    Window {
        width: 50; height: 50; visible: true; flags: Qt.Dialog
        Heard { sequence: "5"; name: "dialog" }
    }
    Window {
        width: 50; height: 50; visible: true; flags: Qt.Tool
        Heard { sequence: "6"; name: "tool" }
    }
    Window {
        width: 50; height: 50
        Heard { sequence: "7"; name: "hidden" }
    }
    Window {
        width: 50; height: 50; visible: true; flags: Qt.Popup
        Heard { sequence: "9"; name: "popup" }
    }
    Window {
        id: alone
        transientParent: null
        width: 50; height: 50; visible: true
        Heard { sequence: "8"; name: "alone" }
    }
}
