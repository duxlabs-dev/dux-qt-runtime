import QtQuick

QtObject {
    Component.onCompleted: {
        let value = "20240229"
        let d = new Date(parseInt(value.slice(0, 4)), parseInt(value.slice(4, 6)) - 1, parseInt(value.slice(6, 8)))
        for (let minutes of [0, 570, 1440]) {
            d.setHours(0, minutes, 0, 0)
            console.log(d.toISOString(), new Date(d.getTime() + 3600000).toISOString())
        }
        d.setHours(10, 0, 0, 0)
        console.log(d.getHours(), d.getMinutes())
        for (let input of ["2024-02-29", "2025-01-02T03:04:05-05:00", "March 5, 2026", "invalid"]) {
            let parsed = new Date(input)
            console.log(isNaN(parsed.getTime()) ? "invalid" : parsed.toISOString())
        }
        let now = Date.now(), slot = 900000
        let next = new Date(Math.ceil(now / slot) * slot)
        console.log(!isNaN(new Date().getTime()), next.getTime() >= now, next.getTime() - now < slot)
        Qt.quit()
    }
}
