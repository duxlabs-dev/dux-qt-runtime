import QtQuick

Window {
    visible: true; width: 120; height: 80
    property string testKey: "Return"
    Item {
        Keys.onPressed: event => { console.log("parent", event.key); event.accepted = true }
        Item {
            focus: true
            Keys.onReturnPressed: event => console.log("specific", event.accepted)
            Keys.onPressed: event => { console.log("child", event.key, event.accepted); event.accepted = false }
            Keys.onReleased: event => { console.log("release", event.key); Qt.quit() }
        }
    }
}
