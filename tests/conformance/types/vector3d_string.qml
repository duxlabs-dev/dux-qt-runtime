import QtQuick

Item {
    property vector3d value

    Component.onCompleted: {
        try { value = "2,3,4" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
