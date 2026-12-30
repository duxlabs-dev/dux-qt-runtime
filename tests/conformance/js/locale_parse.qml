import QtQuick

QtObject {
    function check(l) {
        const d = new Date(2024, 8, 17, 18, 7, 42)
        const f = "dd MMMM yyyy HH:mm:ss"
        console.log(Date.fromLocaleString(l, d.toLocaleString(l, f), f).getTime())
        console.log(Date.fromLocaleDateString(l, d.toLocaleDateString(l, "yyyy-MM-dd"), "yyyy-MM-dd").getTime())
        console.log(Date.fromLocaleTimeString(l, d.toLocaleTimeString(l, "HH:mm:ss"), "HH:mm:ss").getHours())
    }

    Component.onCompleted: {
        for (const name of ["C", "ar_EG", "de_DE", "en_GB", "en_US", "fr_FR", "he_IL", "ja_JP", "pt_BR", "zh_CN"]) {
            console.log(name)
            check(Qt.locale(name))
        }
        Qt.quit()
    }
}
