import QtQuick

Item {
    property date value: new Date(Date.UTC(2020, 0, 2))
    property date other: new Date(Date.UTC(2020, 0, 2))

    Component.onCompleted: {
        let next = new Date(Date.UTC(2020, 0, 2))
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.setUTCDate(5) } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
