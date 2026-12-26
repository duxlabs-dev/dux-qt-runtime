import QtQuick

Item {
    Repeater {
        id: view
        model: 3
        delegate: Item {
            Component.onCompleted: console.log(index, model.index, modelData, model.modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
