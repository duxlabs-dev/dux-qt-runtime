import QtQuick

QtObject {
    function check(l) {
        console.log(l.dateFormat(), l.timeFormat(), l.dateTimeFormat())
        for (let f of [0, 1, 2]) console.log(l.dateFormat(f), l.timeFormat(f), l.dateTimeFormat(f))
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
