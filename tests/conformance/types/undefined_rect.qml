import QtQuick

Item {
    property rect value: Qt.rect(1, 2, 3, 4)

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
