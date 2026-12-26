import QtQuick

Item {
    Instantiator {
        id: view
        model: ListModel { ListElement { title: "x" } }
        delegate: QtObject {
            Component.onCompleted: console.log(index, title, model.title, modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
