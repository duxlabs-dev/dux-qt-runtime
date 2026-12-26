import QtQuick

Item {
    Component { id: make; Item { Component.onCompleted: console.log("parent", parent) } }

    Component.onCompleted: {
        let obj = make.createObject(null)
        console.log(children.length, obj.parent)
        obj.destroy()
        Qt.quit()
    }
}
