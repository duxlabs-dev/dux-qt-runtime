import QtQuick

Item {
    property size value: Qt.size(2, 3)
    property size other: Qt.size(2, 3)

    Component.onCompleted: {
        let next = Qt.size(2, 3)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.height = 4 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
