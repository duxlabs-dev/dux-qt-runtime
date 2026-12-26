import QtQuick

Item {
    property vector3d value: Qt.vector3d(1, 2, 3)

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
