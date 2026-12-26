import QtQuick

Item {
    ObjectModel {
        id: objects
        Item { id: a; objectName: "a" }
        Item { id: b; objectName: "b" }
    }
    Repeater { model: objects }

    Component.onCompleted: {
        console.log(objects.count, objects.get(1) === b, a.ObjectModel.index, b.ObjectModel.index)
        objects.move(0,1)
        console.log(objects.get(0).objectName, a.ObjectModel.index, b.ObjectModel.index)
        Qt.quit()
    }
}
