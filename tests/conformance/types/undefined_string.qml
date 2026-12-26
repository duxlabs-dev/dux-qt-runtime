import QtQuick

Item {
    property string value: "hi"

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
