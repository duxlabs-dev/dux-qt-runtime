import QtQuick

Item {
    Component {
        id: make
        Item {
            onParentChanged: console.log("parent", parent ? parent.objectName : "none")
            Component.onCompleted: console.log("completed", parent.objectName)
        }
    }
    objectName: "host"

    Component.onCompleted: {
        console.log("before", children.length)
        let obj = make.createObject(this)
        console.log("after", children.length, obj.parent === this)
        Qt.quit()
    }
}
