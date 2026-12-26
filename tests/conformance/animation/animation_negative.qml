import QtQuick

Item {
    NumberAnimation { id: n; duration: -5 }
    PauseAnimation { id: p; duration: -1 }
    Component.onCompleted: {
        console.log(n.duration, p.duration)
        Qt.quit()
    }
}
