import QtQuick

Item {
    property matrix4x4 value

    Component.onCompleted: {
        try { value = "1,0,0,0,0,1,0,0,0,0,1,0,2,3,4,1" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
