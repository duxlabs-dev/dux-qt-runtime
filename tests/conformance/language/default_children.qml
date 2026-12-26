import QtQuick

Item {
    Item { objectName: "first" }
    QtObject { objectName: "object" }
    Item { objectName: "last" }

    Component.onCompleted: {
        console.log(data.length, resources.length, children.length)
        for (let i = 0; i < data.length; ++i) console.log(i, data[i].objectName)
        Qt.quit()
    }
}
