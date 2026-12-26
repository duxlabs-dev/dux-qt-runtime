import QtQuick

Item {
    Component { id: make; Item { required property int count; Component.onCompleted: console.log("created") } }

    Component.onCompleted: {
        let obj = make.createObject(this)
        console.log("return", obj)
        console.log("status", make.status, JSON.stringify(make.errorString()))
        Qt.quit()
    }
}
