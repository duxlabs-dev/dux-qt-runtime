import QtQuick

QtObject {
    Component.onCompleted: {
        let d = new Date(Date.UTC(2024, 0, 3, 0, 4, 5))
        console.log(Date.timeZoneUpdated(),d.getTimezoneOffset(),d.toString())
        console.log(Qt.formatDateTime(d,"t tt ttt tttt"), Qt.formatTime(d,"t tt ttt tttt"))
        console.log(Qt.formatDate(d,"t tt ttt tttt"))
        Qt.quit()
    }
}
