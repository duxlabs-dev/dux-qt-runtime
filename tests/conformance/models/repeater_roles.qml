import QtQuick

Item {
    Repeater {
        id: view
        model: ListModel { ListElement { title: "x"; amount: 4 } }
        delegate: Item {
            Component.onCompleted: console.log(index, title, amount, model.title, typeof modelData)
        }
    }

    Component.onCompleted: {
        console.log("count", view.count)
        Qt.quit()
    }
}
