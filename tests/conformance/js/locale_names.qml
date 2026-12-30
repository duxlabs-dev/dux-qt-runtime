import QtQuick

QtObject {
    function check(l) {
        for (let f of [Locale.LongFormat, Locale.ShortFormat, Locale.NarrowFormat]) {
            console.log(l.monthName(0, f), l.standaloneMonthName(11, f), l.dayName(0, f), l.standaloneDayName(6, f))
        }
        console.log(l.monthName(1), l.dayName(1), l.monthName(12), l.dayName(7))
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
