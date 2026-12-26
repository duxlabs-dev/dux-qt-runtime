import QtQuick

Item {
    property vector2d value

    Component.onCompleted: {
        try { value = "6,7" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
