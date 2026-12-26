import QtQuick

Window {
    visible: true; width: 120; height: 80
    property string testKey: "Right"
    Item { id: a; focus: true; KeyNavigation.right: b }
    Item { id: b; onActiveFocusChanged: console.log("b", activeFocus) }
    Timer {
        running: true; interval: 150
        onTriggered: { console.log(a.activeFocus, b.activeFocus, b.KeyNavigation.left === a); Qt.quit() }
    }
}
