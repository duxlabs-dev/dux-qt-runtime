import QtQuick

Item {
    objectName: "root"
    Item { id: leaf; objectName: "leaf" }

    Component.onCompleted: {
        console.log(this, leaf, leaf.parent, leaf.objectName)
        Qt.quit()
    }
}
