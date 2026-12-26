import QtQuick

Item {
    property real value: 1.5

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
