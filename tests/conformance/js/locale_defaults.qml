import QtQuick

QtObject {
    Component.onCompleted: {
        console.log(Qt.formatDate("2024-01-03","ddd d MMM yyyy"), Qt.formatTime("13:45:00","h:mm AP"))
        console.log(Qt.formatDateTime("2024-01-03T11:22:33",Qt.ISODate))
        console.log((1234.56789).toLocaleString(),(1234.56789).toLocaleString(Qt.locale("de_DE"),"g"))
        console.log((12).toLocaleString(Qt.locale("fr")),Qt.locale("fr").toString(12,"f",2))
        console.log(new Date(0).toString(), new Date(0).toDateString(), new Date(0).toTimeString())
        Qt.quit()
    }
}
