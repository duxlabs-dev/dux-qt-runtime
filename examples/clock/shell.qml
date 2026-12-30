import QtQuick
import Quickshell

Window {
    title: "Clock"
    width: 260
    height: 100
    visible: true
    color: "#18191c"

    SystemClock {
        id: clock
        precision: SystemClock.Seconds
    }

    Text {
        anchors.centerIn: parent
        text: Qt.formatDateTime(clock.date, "hh:mm:ss")
        font.pixelSize: 42
        color: "#f4f4f4"
    }
}
