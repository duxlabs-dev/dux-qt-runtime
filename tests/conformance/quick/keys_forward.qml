import QtQuick

Window {
    visible: true; width: 120; height: 80
    property string testKey: "A"
    Item {
        id: receiver
        Keys.onPressed: event => { console.log("forward", event.key); event.accepted = true }
    }
    Item {
        Keys.onPressed: event => { console.log("parent", event.key); event.accepted = true }
        Item {
            focus: true
            Keys.forwardTo: [receiver]
            Keys.onPressed: event => { console.log("child", event.key, event.accepted); event.accepted = false }
            Keys.onReleased: event => { console.log("release", event.key); Qt.quit() }
        }
    }
}
