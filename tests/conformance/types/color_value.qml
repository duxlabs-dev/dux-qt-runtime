import QtQuick

Item {
    property color value: "red"
    property color other: "red"

    Component.onCompleted: {
        let next = Qt.rgba(1, 0, 0, 1)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.g = 0.5 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
