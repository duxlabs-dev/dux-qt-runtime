import QtQuick

Item {
    Component.onCompleted: {
        let c = Qt.createComponent("Nonexistent.qml")
        console.log(c.status, JSON.stringify(c.errorString()))
        Qt.quit()
    }
}
