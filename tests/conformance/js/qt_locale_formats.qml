import QtQuick

QtObject {
    Component.onCompleted: {
        let d = new Date(2024,11,31,13,5,7,5)
        for (let l of [Qt.locale("de_DE"), Qt.locale("ar_EG"), Qt.locale("zh_CN")]) {
            console.log(Qt.formatDate(d,l), Qt.formatTime(d,l), Qt.formatDateTime(d,l))
            console.log(Qt.formatDate(d,l,Locale.LongFormat),Qt.formatTime(d,l,Locale.ShortFormat))
            console.log(d.toLocaleDateString(l,"ddd d MMMM"), d.toLocaleTimeString(l,"h:mm AP"))
        }
        Qt.quit()
    }
}
