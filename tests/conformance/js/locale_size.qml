import QtQuick

QtObject {
    function check(l) {
        for (let n of [0, 1, 1000, 1024, 1536, 12345678]) console.log(l.formattedDataSize(n), l.formattedDataSize(n, 2, Locale.DataSizeSIFormat))
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
