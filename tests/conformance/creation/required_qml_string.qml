import QtQuick

Item {
    Component.onCompleted: {
        try {
            Qt.createQmlObject("import QtQuick; Item { required property int n }", this, "Missing.qml")
        } catch (e) {
            console.log(JSON.stringify(String(e)))
            for (let error of e.qmlErrors) console.log(error.lineNumber, error.columnNumber, error.message)
        }
        Qt.quit()
    }
}
