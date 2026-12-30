import QtQuick

QtObject {
    function check(l) {
        const d = new Date(2024, 1, 29, 17, 4, 3, 120)
        console.log(d.toLocaleString(l), d.toLocaleDateString(l), d.toLocaleTimeString(l))
        for (let f of [0, 1, 2]) console.log(d.toLocaleString(l, f), d.toLocaleDateString(l, f), d.toLocaleTimeString(l, f))
        console.log(d.toLocaleString(l, "ddd d MMMM yyyy 'at' hh:mm:ss.zzz AP"))
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
