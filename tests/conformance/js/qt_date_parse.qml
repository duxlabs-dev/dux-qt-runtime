import QtQuick

QtObject {
    Component.onCompleted: {
        const d = new Date(2025, 0, 29, 21, 12, 42)
        for (let n of ["de_DE", "fr_FR", "en_US", "ar_EG", "ja_JP", "he_IL", "zh_CN", "pt_BR", "C", "en_GB"]) {
            let l = Qt.locale(n)
            console.log(n, Date.fromLocaleString(l, d.toLocaleString(l, 0), 0).getTime(), Date.fromLocaleString(l, d.toLocaleString(l, 1), 1).getTime())
        }
        Qt.quit()
    }
}
