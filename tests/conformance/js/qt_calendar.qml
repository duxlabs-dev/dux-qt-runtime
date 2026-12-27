import QtQuick

QtObject {
    property string language: "en_US"
    readonly property var current: Qt.locale(language)
    readonly property int first: current.firstDayOfWeek % 7
    readonly property date day: new Date(2026, 11, 24, 17, 15)
    readonly property string label: day.toLocaleDateString(current, "dddd, d MMMM")
    readonly property string clock: day.toLocaleTimeString(current, "h:mm AP")
    function show() {
        console.log(current.name, first, label, clock)
        console.log(Array.from({ length: 7 }, (_, i) => current.standaloneDayName((i + first) % 7, Locale.ShortFormat)))
    }
    Component.onCompleted: {
        show()
        language = "de_DE"
        show()
        language = "ar_EG"
        show()
        Qt.quit()
    }
}
