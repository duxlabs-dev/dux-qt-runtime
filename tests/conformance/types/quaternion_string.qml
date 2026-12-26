import QtQuick

Item {
    property quaternion value

    Component.onCompleted: {
        try { value = "4,3,2,1" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
