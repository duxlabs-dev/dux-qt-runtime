import QtQuick

Item {
    property date value: new Date(Date.UTC(2020, 0, 2))

    Component.onCompleted: {
        try { value = undefined } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
