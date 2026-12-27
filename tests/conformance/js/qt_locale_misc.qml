import QtQuick

QtObject {
    Component.onCompleted: {
        let l=Qt.locale("en_US")
        console.log(l.name, l.nativeCountryName, l.uiLanguages, l.numberOptions)
        console.log(typeof l.createSeparatedList, typeof l.quoteString, typeof l.toUpper, typeof l.toLower, typeof l.toCurrencyString, typeof l.formattedDataSize)
        console.log(typeof l.toDateTime, typeof l.toDate, typeof l.toTime, typeof l.toDouble)
        console.log(JSON.stringify([l.monthName(-1), l.dayName(-1), l.dayName(8)]))
        console.log(l.toString(12345678), l.toString(12345678.9), l.toString(0.00001234567))
        console.log(l.createSeparatedList(["A","B","C"]),l.createSeparatedList(["A","B"]))
        Qt.quit()
    }
}
