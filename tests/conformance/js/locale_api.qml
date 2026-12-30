import QtQuick

QtObject {
    Component.onCompleted: {
        let l = Qt.locale("de_DE"), d = new Date(2024, 8, 3, 14, 5, 6)
        console.log(l.language, l.territory, l.country, l.script, l.bcp47Name, JSON.stringify(l.uiLanguages))
        console.log(l.toString(), String(l), l.numberOptions, l.collation)
        console.log(l.toString(d), l.toString(d, "dddd"), l.toString(d, Locale.ShortFormat))
        console.log(Qt.formatDate(d,l), Qt.formatTime(d,l,1), Qt.formatDateTime(d,l,0))
        console.log(d.toLocaleString(), d.toLocaleDateString(), d.toLocaleTimeString())
        console.log(Date.fromLocaleTimeString(l,"14:05","HH:mm").getHours())
        console.log(Locale.Sunday,Locale.Monday,Locale.DataSizeIecFormat, Locale.ImperialSystem, Locale.CurrencySymbol)
        console.log(Qt.locale().name, Qt.locale("xx").name)
        Qt.quit()
    }
}
