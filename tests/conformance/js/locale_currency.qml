import QtQuick

QtObject {
    function check(l) {
        console.log(JSON.stringify([l.currencySymbol(), l.currencySymbol(0), l.currencySymbol(1), l.currencySymbol(2)]))
        console.log((1234.5).toLocaleCurrencyString(l), (-42).toLocaleCurrencyString(l, "X"))
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
