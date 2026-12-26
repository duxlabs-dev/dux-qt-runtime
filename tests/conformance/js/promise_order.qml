import QtQuick

Item {
    Component.onCompleted: {
        Promise.resolve().then(() => console.log("then"))
        Qt.callLater(() => console.log("later"))
        new Promise(resolve => { console.log("executor"); resolve(4) }).then(v => console.log("value", v))
        console.log("end")
        Qt.callLater(() => Qt.callLater(Qt.quit))
    }
}
