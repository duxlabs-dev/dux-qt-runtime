import QtQuick

Item {
    property vector4d value: Qt.vector4d(1, 2, 3, 4)
    property vector4d other: Qt.vector4d(1, 2, 3, 4)

    Component.onCompleted: {
        let next = Qt.vector4d(1, 2, 3, 4)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.w = 8 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
