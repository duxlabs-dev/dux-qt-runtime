import QtQuick

Item {
    Component { id: make; Item { property int result: parent.width + 1 } }
    Item { id: host; width: 3 }

    Component.onCompleted: {
        let child = make.createObject(host)
        console.log(child.result)
        child.parent = this
        console.log(child.result)
        Qt.quit()
    }
}
