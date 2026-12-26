import QtQuick

Item {
    id: root
    states: State {
        id: big
        name: "big"
        PropertyChanges { id: named; target: root; height: 7; Component.onCompleted: console.log("named") }
        StateChangeScript { script: console.log("script"); Component.onCompleted: console.log("script made") }
        PropertyChanges { target: root; width: 42; Component.onCompleted: console.log("op") }
    }
    transitions: Transition {
        id: tr
        NumberAnimation { duration: 0; property: "width"; Component.onCompleted: console.log("animation 1") }
        NumberAnimation { id: n; duration: 0; property: "height"; Component.onCompleted: console.log("animation 2") }
    }
    Component.onCompleted: {
        console.log("start", big.changes.length, tr.animations.length)
        state = "big"
        console.log("now", width, height, big.changes.length, tr.animations.length)
        Qt.quit()
    }
}
