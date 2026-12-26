import QtQuick

Item {
    Instantiator {
        id: view
        model: [{key: 1}, {key: 2}]
        delegate: QtObject {
            Component.onCompleted: console.log(index, modelData.key, model.modelData.key)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
