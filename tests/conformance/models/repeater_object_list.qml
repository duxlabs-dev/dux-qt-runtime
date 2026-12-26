import QtQuick

Item {
    property list<QtObject> records: [QtObject { objectName: "first" }, QtObject { objectName: "second" }]
    Repeater {
        id: view
        model: records
        delegate: Item {
            Component.onCompleted: console.log(index, modelData.objectName, JSON.stringify(model.objectName))
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
