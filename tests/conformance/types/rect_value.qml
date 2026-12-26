import QtQuick

Item {
    property rect value: Qt.rect(1, 2, 3, 4)
    property rect other: Qt.rect(1, 2, 3, 4)

    Component.onCompleted: {
        let next = Qt.rect(1, 2, 3, 4)
        console.log(typeof value, String(value))
        console.log(value == other, value === other, value == next, value === next)
        try { value.width = 9 } catch (e) { console.log(String(e)) }
        console.log(String(value), String(other), value == other)
        Qt.quit()
    }
}
