import QtQuick

Item {
    Repeater {
        model: ListModel { ListElement { title: "a"; value: 7 } }
        delegate: Item {
            required property string title
            Component.onCompleted: console.log(title, typeof value, typeof model, typeof index, typeof modelData)
        }
    }

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
