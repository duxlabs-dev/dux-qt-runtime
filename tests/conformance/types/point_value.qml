import QtQuick

Item {
    property point value: Qt.point(1, 2)
    property point other: Qt.point(1, 2)

    Component.onCompleted: {
        let next = Qt.point(1, 2)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.y = 7 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
