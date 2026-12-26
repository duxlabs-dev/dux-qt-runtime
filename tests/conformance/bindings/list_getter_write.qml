import QtQml

QtObject {
    id: root
    property list<QtObject> items
    property int count: 0
    Component.onCompleted: {
        let a = [null]
        Object.defineProperty(a, "0", { get: function() { count++; return root } })
        items = a
        console.log(count, items.length, items[0] === root)
        Qt.quit()
    }
}
