import QtQuick
import "rows_alike"

Item {
    id: root
    property real price: 1234.5
    property string separator: Look.locale.decimalPoint

    ListModel { id: rows }
    Repeater {
        model: rows
        Item {
            required property string name
            property string point: Look.locale.decimalPoint
            property string sum: root.price.toLocaleString(Look.locale, "f", 2)
            property string day: Look.locale.dayName(1)
            property string shown: root.separator + point
            property string language: Look.locale.name
            Component.onCompleted: console.log(name, point, sum, day, shown, language)
        }
    }
    function add(n, name) {
        for (let i = 0; i < n; i++)
            rows.append({ name: name + i })
    }
    Component.onCompleted: {
        add(6, "en")
        rows.clear()
        Look.locale = Qt.locale("de_DE")
        add(3, "de")
        root.price = 2.25
        add(2, "less")
        Look.locale = Qt.locale("en_US")
        add(2, "back")
        Qt.quit()
    }
}
