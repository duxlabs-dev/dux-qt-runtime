import QtQuick

Item {
    property vector2d value: Qt.vector2d(1, 2)
    property vector2d other: Qt.vector2d(1, 2)

    Component.onCompleted: {
        let next = Qt.vector2d(1, 2)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.x = 5 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
