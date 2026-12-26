import QtQuick

Item {
    property quaternion value: Qt.quaternion(1, 2, 3, 4)
    property quaternion other: Qt.quaternion(1, 2, 3, 4)

    Component.onCompleted: {
        let next = Qt.quaternion(1, 2, 3, 4)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.scalar = 0 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
