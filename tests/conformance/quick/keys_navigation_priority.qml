import QtQuick

Window {
    id: win
    visible: true; width: 120; height: 80
    property var input: ["key Right", "key Left", "call toB", "key Left", "key Right"]
    function toB() { b.forceActiveFocus() }
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    Item { id: a; objectName: "a"; focus: true; KeyNavigation.right: b; Keys.onPressed: e => { console.log("a pressed", e.key); e.accepted = true } }
    Item { id: b; objectName: "b"; KeyNavigation.priority: KeyNavigation.AfterItem; Keys.onPressed: e => { console.log("b pressed", e.key); e.accepted = true } }
}
