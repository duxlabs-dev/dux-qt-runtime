import QtQuick

QtObject {
    function stamp(d) {
        const pad = n => String(n).padStart(2, "0")
        const day = d.getUTCFullYear() + pad(d.getUTCMonth() + 1) + pad(d.getUTCDate())
        const clock = pad(d.getUTCHours()) + pad(d.getUTCMinutes()) + pad(d.getUTCSeconds())
        console.log(day, day + "T" + clock + "Z")
    }
    Component.onCompleted: {
        let start = new Date("2026-12-30T18:55:09-05:00")
        let moved = new Date(start)
        moved.setDate(moved.getDate() + 1)
        moved.setMinutes(moved.getMinutes() + 15)
        stamp(start)
        stamp(moved)
        console.log(moved.toISOString(), Math.round((moved.getTime() - start.getTime()) / 86400000))
        let keys = ["b", "a", "c"].map(id => id + "|id|" + new Date(start).getTime())
        console.log(keys.sort((a, b) => a.localeCompare(b)))
        for (let code of ["en", "de", "fr", "ja", "pt", "ar", "he", "zh"])
            console.log(code, Qt.locale(code).nativeLanguageName)
        Qt.quit()
    }
}
