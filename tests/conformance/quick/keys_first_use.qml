import QtQuick

Window {
    visible: true
    width: 120
    height: 80
    property var input: ["key A", "call listen", "key B"]
    function listen() {
        console.log("same", child.Keys === receiver)
        child.Keys.pressed.connect(e => console.log("connected", e.key))
    }
    property var receiver
    Item {
        id: child
        focus: true
        Keys.onPressed: e => {
            console.log("declared", e.key, Keys.enabled)
            receiver = child.Keys
            e.accepted = true
        }
        Component.onCompleted: console.log("ready")
    }
}
