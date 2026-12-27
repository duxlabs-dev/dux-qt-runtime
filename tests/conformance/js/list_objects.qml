import QtQuick

Item {
    Item { id: a; objectName: "A" }
    Item { id: b; objectName: "B" }
    property list<Item> objects: [a, b]

    Component.onCompleted: {
        console.log(objects.indexOf(b), objects.includes(a))
        console.log(objects.pop().objectName, objects.length)
        objects.unshift(b)
        console.log(objects.map(o => o.objectName))
        Qt.quit()
    }
}
