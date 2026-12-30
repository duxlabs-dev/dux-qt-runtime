// Whether 'g' writes an exponent is decided by the rounded number.
import QtQml
QtObject {
    Component.onCompleted: {
        const c = Qt.locale("C")
        for (const n of [999999.5, -999999.5, 999999.4, 0.000099999999, 0.00009999994, 0.0001, 0, 1e6, 123456, 5e-324])
            console.log(n, n.toLocaleString(c, "g", 6), c.toString(n))
        console.log([99.5, 9.95, 0.5, 94].map(n => n.toLocaleString(c, "g", 2)), [9.5, 0.95, 4].map(n => n.toLocaleString(c, "g", 0)))
        const german = Qt.locale("de_DE")
        console.log(german.toString(999999.5, "g", 6), german.toString(99999.95, "g", 6))
        c.numberOptions = Locale.IncludeTrailingZeroesAfterDot
        console.log([9.9999996, 9.5, 999999.5].map(n => n.toLocaleString(c, "g", 6)))
        Qt.quit()
    }
}
