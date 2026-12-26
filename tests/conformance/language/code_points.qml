import QtQuick
Item {
    Component.onCompleted: {
        const points = [0, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000, 0xffff, 0x10000, 0x10ffff, -1, 0.5, 0x110000, NaN, Infinity]
        for (const point of points) {
            try {
                const s = String.fromCodePoint(point)
                console.log(point, s.length, s.codePointAt(0))
            } catch (error) {
                console.log(point, error.name)
            }
        }
        for (const sample of ["fire", "🔥", "👍🏽", "a👩🏿‍🚒b"]) {
            const units = sample.split("").map(c => c.codePointAt(0))
            console.log(sample, units.map(u => String.fromCodePoint(u)).join("") === sample, String.fromCodePoint(...units) === sample)
        }
        Qt.quit()
    }
}
