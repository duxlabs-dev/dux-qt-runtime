import QtQuick

Item {
    ObjectModel { id: objects }
    Item { id: a; objectName: "a" }
    Item { id: b; objectName: "b" }

    Component.onCompleted: {
        objects.append(a)
        objects.insert(0,b)
        console.log(objects.count, objects.get(0).objectName, a.ObjectModel.index)
        objects.remove(1)
        console.log(objects.count, a.ObjectModel.index)
        objects.clear()
        console.log(objects.count, b.ObjectModel.index)
        Qt.quit()
    }
}
