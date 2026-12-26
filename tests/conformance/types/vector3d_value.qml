import QtQuick

Item {
    property vector3d value: Qt.vector3d(1, 2, 3)
    property vector3d other: Qt.vector3d(1, 2, 3)

    Component.onCompleted: {
        let next = Qt.vector3d(1, 2, 3)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.z = 6 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
