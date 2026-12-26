import QtQuick

Item {
    property list<QtObject> records: [QtObject { objectName: "first" }, QtObject { objectName: "second" }]
    Instantiator {
        id: view
        model: records
        delegate: QtObject {
            Component.onCompleted: console.log(index, modelData.objectName, JSON.stringify(model.objectName))
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
