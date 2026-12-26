import QtQuick

Item {
    id: root
    states: State {
        name: "big"
        PropertyChanges { target: root; width: 3 }
        Component.onCompleted: console.log("state")
    }
    transitions: Transition {
        NumberAnimation { duration: 0; property: "width"; Component.onCompleted: console.log("animation") }
        Component.onCompleted: console.log("transition")
    }
    Component.onCompleted: {
        console.log("root", width)
        state = "big"
        console.log("changed", width)
        Qt.quit()
    }
}
