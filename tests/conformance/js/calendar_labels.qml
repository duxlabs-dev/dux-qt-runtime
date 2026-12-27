import QtQuick

QtObject {
    Component.onCompleted: {
        let d = new Date(2028, 1, 29, 13, 5)
        for (let language of ["en", "fr", "ja", "pt_BR", "he_IL", "zh_CN"]) {
            let locale = Qt.locale(language)
            console.log(locale.name, locale.monthName(d.getMonth(), Locale.LongFormat) + " " + d.getFullYear())
            for (let pattern of ["MMM d, yyyy", "MMMM yyyy", "dddd, MMMM d", "dddd, MMM d",
                                 "dddd, MMMM d, yyyy", "MMM d", "dddd, MMM d, yyyy", "yyyy-MM-dd", "ddd, MMM d, yyyy"])
                console.log(d.toLocaleDateString(locale, pattern))
        }
        Qt.quit()
    }
}
