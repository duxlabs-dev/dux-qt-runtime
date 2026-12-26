import QtQuick

Item {
    property quaternion value: Qt.quaternion(1, 2, 3, 4)

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
