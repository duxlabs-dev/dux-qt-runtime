import QtQuick

Item {
    property size value

    Component.onCompleted: {
        try { value = "10x11" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
