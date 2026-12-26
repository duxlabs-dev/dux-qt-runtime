import QtQuick

Item {
    property vector2d value: Qt.vector2d(1, 2)

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
