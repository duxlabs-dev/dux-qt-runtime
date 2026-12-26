import QtQuick

Item {
    Timer { id: alarm; interval: 0; onTriggered: { console.log("timer"); Qt.quit() } }

    Component.onCompleted: {
        alarm.start()
        console.log("start")
        Qt.callLater(() => console.log("later"))
    }
}
