import QtQuick

Window {
    visible: true; width: 120; height: 80
    property string testKey: "A"
    Item {
        Keys.onPressed: event => { console.log("parent", event.key); event.accepted = true }
        TextInput {
            focus: true
            Keys.priority: Keys.AfterItem
            onTextChanged: console.log("text", text)
            Keys.onPressed: event => { console.log("child", event.key, event.accepted); event.accepted = false }
            Keys.onReleased: event => { console.log("release", event.key); Qt.quit() }
        }
    }
}
