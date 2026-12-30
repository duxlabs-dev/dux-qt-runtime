import QtQuick

QtObject {
    function check(l) {
        console.log(JSON.stringify([l.name, l.nativeLanguageName, l.nativeTerritoryName, l.nativeCountryName]))
        console.log(l.firstDayOfWeek, JSON.stringify(l.weekDays), l.measurementSystem, l.textDirection, l.amText, l.pmText)
        console.log(l.decimalPoint, l.groupSeparator, l.zeroDigit, l.negativeSign, l.positiveSign, l.percent, l.exponential)
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
