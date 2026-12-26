import QtQuick

Item {
    Repeater {
        id: view
        model: ["x", "y"]
        delegate: Item {
            Component.onCompleted: console.log(index, modelData, model.modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
