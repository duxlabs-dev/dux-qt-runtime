import QtQuick

Item {
    property url value

    Component.onCompleted: {
        try { value = "sub/file.txt" } catch (e) { console.log(String(e)) }
        console.log(typeof value, String(value))
        Qt.quit()
    }
}
