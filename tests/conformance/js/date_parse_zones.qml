// An offset with UTC before it, and seconds that no clock shows.
import QtQml
QtObject {
    readonly property var c: Qt.locale("C")
    function parse(text, format) {
        const date = Date.fromLocaleString(c, text, format)
        return isNaN(date) ? "invalid" : date.toISOString()
    }
    Component.onCompleted: {
        const zones = ["UTC+02:00", "UTC-0230", "UTC", "+02:00", "-0230"]
        for (const t of ["t", "tt", "ttt", "tttt"])
            console.log(t, zones.slice(0, t.length === 4 ? 3 : 5).map(zone => parse("2024-03-01 10:15 " + zone, "yyyy-MM-dd HH:mm " + t)))
        console.log(["23:59:59", "23:59:60"].map(time => parse("2024-02-01 " + time + " Z", "yyyy-MM-dd HH:mm:ss t")))
        console.log(isNaN(Date.fromLocaleTimeString(c, "23:59:60", "HH:mm:ss")), isNaN(Date.fromLocaleTimeString(c, "23:59:59", "HH:mm:ss")))
        Qt.quit()
    }
}
