import QtQuick

Item {
    id: root
    states: State {
        id: big
        name: "big"
        PropertyChanges { target: root; width: 42; Component.onCompleted: console.log("op") }
    }
    transitions: Transition {
        id: tr
        NumberAnimation { duration: 0; property: "width"; Component.onCompleted: console.log("animation 1") }
        NumberAnimation { duration: 0; property: "height"; Component.onCompleted: console.log("animation 2") }
    }
    Component.onCompleted: {
        console.log("start", big.changes.length, tr.animations.length)
        state = "big"
        console.log("now", width, big.changes.length, tr.animations.length)
        Qt.quit()
    }
}
