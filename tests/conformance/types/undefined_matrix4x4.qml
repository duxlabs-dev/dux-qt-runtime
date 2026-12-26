import QtQuick

Item {
    property matrix4x4 value: Qt.matrix4x4()

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
