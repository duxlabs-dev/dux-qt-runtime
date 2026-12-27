import QtQml

QtObject {
    Component.onCompleted: {
        for (const zone of ["Z", "+00:00", "-04:00", "+05:30", "+1245", "-03:30"]) {
            const s = "2026-03-08T02:30:45.123" + zone
            console.log(zone, Qt.formatDateTime(s, "yyyy-MM-dd HH:mm:ss.zzz t tt ttt tttt"))
            console.log(Qt.formatDateTime(s, Qt.ISODate), Qt.formatDateTime(s, Qt.ISODateWithMs),
                        Qt.formatDateTime(s, Qt.RFC2822Date), Qt.formatDateTime(s, Qt.TextDate))
        }
        Qt.quit()
    }
}
