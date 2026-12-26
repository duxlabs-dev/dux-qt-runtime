import QtQuick

Item {
    property vector4d value: Qt.vector4d(1, 2, 3, 4)

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
