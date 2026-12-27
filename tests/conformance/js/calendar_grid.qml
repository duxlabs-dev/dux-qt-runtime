import QtQuick

QtObject {
    function week(d) {
        let thursday = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()))
        thursday.setUTCDate(thursday.getUTCDate() + 4 - (thursday.getUTCDay() || 7))
        let base = new Date(Date.UTC(thursday.getUTCFullYear(), 0, 1))
        return Math.ceil(((thursday - base) / 86400000 + 1) / 7)
    }
    Component.onCompleted: {
        for (let first of [0, 1, 6]) {
            let start = new Date(2021, 0, 1)
            start.setDate(start.getDate() - (start.getDay() - first + 7) % 7)
            for (let i = 0; i < 6; ++i) {
                let d = new Date(start)
                d.setDate(d.getDate() + 7 * i)
                console.log(d.toISOString(), week(d))
            }
        }
        let leap = new Date(2024, 1, 29)
        leap.setFullYear(leap.getFullYear() + 1)
        let jan = new Date(2024, 0, 31)
        jan.setMonth(jan.getMonth() + 1)
        console.log(leap.toISOString(), jan.toISOString(), new Date(2026, -1, 0).toISOString())
        Qt.quit()
    }
}
