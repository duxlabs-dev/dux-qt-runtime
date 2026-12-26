import QtQuick

Item {
    property rect value

    Component.onCompleted: {
        try { value = "5,6,7x8" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
