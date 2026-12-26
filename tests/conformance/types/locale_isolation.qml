import QtQml
QtObject {
    Component.onCompleted: {
        const a = Qt.locale("en_US"), b = Qt.locale("en_US")
        const options = b.numberOptions
        a.numberOptions = options ^ 1
        console.log(a.numberOptions !== b.numberOptions, b.numberOptions === options)
        console.log(a.weekDays === b.weekDays, a.uiLanguages === b.uiLanguages)
        for (const name of ["de", "es", "ja", "ko", "fr", "it", "ru", "hi", "pl"])
            Qt.locale(name)
        console.log(a.monthName(0), b.monthName(0), Qt.locale("en_US").numberOptions === options)
        Qt.quit()
    }
}
