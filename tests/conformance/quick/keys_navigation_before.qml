import QtQuick

Window {
    id: win
    visible: true; width: 120; height: 80
    property var input: ["key Right", "key Left", "key A"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    Item { id: a; objectName: "a"; focus: true; KeyNavigation.priority: KeyNavigation.BeforeItem; KeyNavigation.right: b; Keys.onPressed: e => { console.log("a pressed", e.key); e.accepted = true } }
    Item { id: b; objectName: "b"; Keys.onReleased: e => console.log("b released", e.key); Keys.onPressed: e => console.log("b pressed", e.key) }
}
