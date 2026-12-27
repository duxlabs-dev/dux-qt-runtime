import QtQuick

Item {
    property string title: "root"
    Repeater {
        model: ListModel { ListElement { title: "role" } }
        delegate: Item {
            property string title: "local"
            Component.onCompleted: console.log(title, model.title, index)
        }
    }

    Component.onCompleted: {
        console.log(title)
        Qt.quit()
    }
}
