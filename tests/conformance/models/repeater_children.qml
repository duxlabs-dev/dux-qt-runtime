import QtQuick

Item {
    Item { objectName: "first" }
    Repeater { objectName: "repeater"; model: 3; delegate: Item { objectName: "child" + index } }
    Item { objectName: "last" }

    Component.onCompleted: {
        for (let item of children) console.log(item.objectName)
        Qt.quit()
    }
}
