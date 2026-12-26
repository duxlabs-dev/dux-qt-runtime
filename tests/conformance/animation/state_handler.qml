import QtQuick

Item {
    id: root
    property bool once: false
    states: State {
        name: "big"
        PropertyChanges { target: root; Component.onCompleted: console.log("op") }
    }
    Component.onCompleted: {
        if (once) { console.log("again"); return }
        once = true
        console.log("start")
        state = "big"
        console.log("emit")
        root.Component.completed()
        state = ""
        console.log("restored")
        root.Component.completed()
        console.log("done")
        Qt.quit()
    }
}
