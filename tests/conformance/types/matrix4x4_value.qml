import QtQuick

Item {
    property matrix4x4 value: Qt.matrix4x4()
    property matrix4x4 other: Qt.matrix4x4()

    Component.onCompleted: {
        let next = Qt.matrix4x4()
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.m12 = 2 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
