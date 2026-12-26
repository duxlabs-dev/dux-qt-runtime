import QtQuick

Item {
    Item { id: a }
    Item { id: b }
    Item { id: c }
    states: State {
        name: "go"
        PropertyChanges { a.x: 18; b.x: 26; c.x: 40 }
    }
    transitions: Transition {
        NumberAnimation { property: "x"; exclude: [b]; duration: 32 }
        onRunningChanged: if (!running) { console.log("end", a.x, b.x, c.x); Qt.quit() }
    }
    Component.onCompleted: {
        state = "go"
        console.log("start", a.x, b.x, c.x)
    }
}
