import QtQuick

Item {
    Repeater {
        id: view
        model: ListModel { ListElement { title: "x" } }
        delegate: Item {
            Component.onCompleted: console.log(index, title, model.title, modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
