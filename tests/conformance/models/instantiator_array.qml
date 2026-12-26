import QtQuick

Item {
    Instantiator {
        id: view
        model: ["x", "y"]
        delegate: QtObject {
            Component.onCompleted: console.log(index, modelData, model.modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
