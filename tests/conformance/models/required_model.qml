import QtQuick

Item {
    Repeater {
        model: ListModel { ListElement { title: "a"; amount: 6 } }
        delegate: Item {
            required property int index
            required property var model
            required property string title
            Component.onCompleted: console.log(index, model.title, title, model.amount)
        }
    }

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
