import QtQuick

Item {
    Timer {
        interval: 10; triggeredOnStart: true; running: true
        onTriggered: { console.log("tick", running); if (!running) Qt.quit() }
        onRunningChanged: console.log("running", running)
    }
    Component.onCompleted: console.log("completed")
}
