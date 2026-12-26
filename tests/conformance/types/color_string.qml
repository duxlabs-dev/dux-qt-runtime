import QtQuick

Item {
    property color value

    Component.onCompleted: {
        try { value = "#80402010" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
