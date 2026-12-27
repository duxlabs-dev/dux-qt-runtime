import QtQuick

QtObject {
    Component.onCompleted: {
        const d = new Date(2024, 1, 29, 17, 4, 3, 120)
        for (let f of [Qt.TextDate, Qt.ISODate, Qt.ISODateWithMs, Qt.RFC2822Date]) console.log(f, Qt.formatDate(d, f), Qt.formatTime(d, f), Qt.formatDateTime(d, f))
        console.log(Qt.formatDate(d), Qt.formatTime(d), Qt.formatDateTime(d))
        console.log(Qt.formatDateTime(d, "d dd ddd dddd M MM MMM MMMM y yy yyy yyyy 'o''clock'"))
        console.log(Qt.formatDateTime(d, "h hh H HH m mm s ss z zz zzz AP ap a A aP Ap t tt ttt tttt"))
        console.log(Qt.formatTime(d,"yyyy-MM-dd hh:mm:ss"), Qt.formatDate(d,"yyyy-MM-dd hh:mm:ss"))
        Qt.quit()
    }
}
