import QtQuick

QtObject {
    Component.onCompleted: {
        const l = Qt.locale("en_US")
        for (let n of [0,1,11,12,13,23]) {
            const d = new Date(2024,11,31,n,0,2,5)
            console.log(Qt.formatTime(d,"h hh H HH Ap aP a A"), d.toLocaleString(l,"h:mm AP"), Date.fromLocaleTimeString(l,d.toLocaleTimeString(l,1),1).getHours())
        }
        Qt.quit()
    }
}
