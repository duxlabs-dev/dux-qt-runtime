import QtQuick

Item {
    Timer { id: a; interval: 1; onTriggered: console.log("a") }
    Timer { id: b; interval: 1; onTriggered: console.log("b") }
    Timer { interval: 50; running: true; onTriggered: { console.log("end"); Qt.quit() } }

    Component.onCompleted: {
        b.start()
        a.start()
    }
}
