import QtQuick

QtObject {
    Component.onCompleted: {
        let locale = Qt.locale()
        let date = new Date(2024, 0, 1)
        console.log(locale.name, locale.firstDayOfWeek, locale.dayName(1, Locale.LongFormat), locale.decimalPoint)
        console.log(date.toLocaleDateString(locale, "dddd yyyy"), (1234.5).toLocaleString(locale, "f", 1))
        console.log(date.toLocaleDateString(Qt.locale("en_US"), "dddd yyyy"))
        let x = new XMLHttpRequest()
        x.open("GET", Qt.resolvedUrl("environment.qml"))
        x.onreadystatechange = function() {
            if (x.readyState === 4) {
                console.log(x.status, x.responseText.startsWith("import QtQuick"))
                Qt.quit()
            }
        }
        x.send()
    }
}
