import QtQuick

Item {
    property point value

    Component.onCompleted: {
        try { value = "8,9" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
