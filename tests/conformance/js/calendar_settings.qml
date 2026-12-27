import QtQuick

QtObject {
    property string language: ""
    property string timeLocale: ""
    readonly property var locale: timeLocale ? Qt.locale(timeLocale) : language ? Qt.locale(language) : Qt.locale()
    readonly property int first: locale.firstDayOfWeek % 7
    readonly property bool use24: !/[aA]/.test(locale.timeFormat(Locale.ShortFormat).replace(/'[^']*'/g, ""))
    function show() {
        let days = [], months = []
        for (let i = 0; i < 7; ++i) {
            let day = (first + i) % 7
            days.push(locale.dayName(day, Locale.ShortFormat), locale.dayName(day, Locale.LongFormat))
        }
        for (let m = 0; m < 12; ++m)
            months.push(locale.monthName(m, Locale.LongFormat), locale.monthName(m, Locale.ShortFormat))
        console.log(locale.name, first, use24, days.join(" "), months.join(" "))
        for (let mins of [0, 615, 795, 1440]) {
            let d = new Date(2000, 0, 1, Math.floor(mins / 60), mins % 60)
            console.log(d.toLocaleTimeString(locale, use24 ? "HH:mm" : "h:mm AP"))
        }
    }
    Component.onCompleted: {
        show()
        language = "en"
        show()
        timeLocale = "de_DE"
        show()
        timeLocale = "ar_EG"
        show()
        Qt.quit()
    }
}
