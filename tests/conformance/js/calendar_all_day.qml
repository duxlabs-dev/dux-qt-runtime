import QtQuick

QtObject {
    Component.onCompleted: {
        for (let iso of ["2024-02-29T00:00:00Z", "2026-12-31T00:00:00.000Z"]) {
            let utc = new Date(iso)
            let day = new Date(utc.getUTCFullYear(), utc.getUTCMonth(), utc.getUTCDate())
            let y = day.getFullYear(), m = day.getMonth(), d = day.getDate()
            let start = new Date(Date.UTC(y, m, d))
            let end = new Date(Date.UTC(y, m, d + 1))
            console.log(start.toISOString(), end.toISOString(), end.getTime() - start.getTime())
            let inclusive = new Date(end)
            inclusive.setDate(inclusive.getDate() - 1)
            console.log(inclusive.getTime() === day.getTime(), inclusive.getHours(), inclusive.getMinutes(), inclusive.getSeconds())
        }
        Qt.quit()
    }
}
