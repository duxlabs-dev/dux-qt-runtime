import QtQuick

Item {
    Instantiator {
        id: view
        model: 3
        delegate: QtObject {
            Component.onCompleted: console.log(index, model.index, modelData, model.modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
