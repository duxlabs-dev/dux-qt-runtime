import QtQuick

Item {
    Instantiator {
        id: view
        model: ListModel { ListElement { title: "x"; amount: 4 } }
        delegate: QtObject {
            Component.onCompleted: console.log(index, title, amount, model.title, typeof modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
