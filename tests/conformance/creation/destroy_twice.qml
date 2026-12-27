import QtQuick

Item {
    Component { id: make; QtObject { Component.onDestruction: console.log("destroy") } }

    Component.onCompleted: {
        let obj = make.createObject(this)
        obj.destroy()
        obj.destroy()
        console.log("queued")
        Qt.callLater(Qt.quit)
    }
}
