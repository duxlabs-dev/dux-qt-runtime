import QtQuick

QtObject {
    Component.onCompleted: {
        let l = Qt.locale("en_US")
        for (let d of ["2024-02-31","2024-13-01","bad"]) {
            console.log(Date.fromLocaleDateString(l, d, "yyyy-MM-dd").getTime())
        }
        console.log(JSON.stringify([Qt.formatDate(new Date(NaN), "yyyy"), Qt.formatTime(new Date(NaN), "h"), new Date(NaN).toLocaleString(l)]))
        Qt.quit()
    }
}
