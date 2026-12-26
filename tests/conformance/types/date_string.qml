import QtQuick

Item {
    property date value

    Component.onCompleted: {
        try { value = "2024-01-01" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
