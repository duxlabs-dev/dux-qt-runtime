import QtQuick

Window {
    id: win
    visible: true; width: 120; height: 80
    property var input: ["key Right", "key Right", "key Left", "key Down", "key Tab", "key Backtab shift", "key Up"]
    onActiveFocusItemChanged: console.log("item", activeFocusItem?.objectName)
    contentItem.objectName: "content"
    Item { id: a; objectName: "a"; focus: true; KeyNavigation.right: b; KeyNavigation.down: s; KeyNavigation.tab: c }
    Item { id: b; objectName: "b"; visible: false; KeyNavigation.right: c }
    Item { id: c; objectName: "c"; KeyNavigation.up: d }
    Item { id: d; objectName: "d"; enabled: false }
    FocusScope { id: s; objectName: "s"; KeyNavigation.tab: c; Item { objectName: "in"; focus: true } }
    Component.onCompleted: console.log(b.KeyNavigation.left === a, c.KeyNavigation.left === b, s.KeyNavigation.up === a, c.KeyNavigation.backtab === a, c.KeyNavigation.backtab === s, a.KeyNavigation.priority)
}
