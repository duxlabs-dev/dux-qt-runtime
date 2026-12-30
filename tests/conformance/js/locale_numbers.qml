import QtQuick

QtObject {
    function check(l) {
        const n = 12345.625
        console.log(n.toLocaleString(l), n.toLocaleString(l, "f", 3), n.toLocaleString(l, "e", 2))
        console.log(l.toString(n), l.toString(n, "f", 1), l.toString(123456))
        console.log(Number.fromLocaleString(l, n.toLocaleString(l, "f", 3)))
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
