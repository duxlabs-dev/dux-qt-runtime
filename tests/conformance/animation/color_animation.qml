import QtQuick

Item {
    property color tint: "red"
    ColorAnimation on tint {
        to: "blue"; duration: 30
        onStarted: console.log("start", tint)
        onFinished: { console.log("finish", tint); Qt.quit() }
    }
}
