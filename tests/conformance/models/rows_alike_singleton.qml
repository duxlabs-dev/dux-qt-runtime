import QtQuick
import "rows_alike"

// What a singleton holds: a number, an object, nothing, and code that is no function of what it reads.
Item {
    id: root
    property QtObject a: QtObject { property string label: "a"; property int size: 3 }
    property QtObject b: QtObject { property string label: "b"; property int size: 3 }
    property var plain: ({ n: 1 })
    property var box: ({ made: 0 })

    Component {
        id: part
        Item {
            property string name
            property string label: Look.current ? Look.current.label : "none"
            property int size: Look.current?.size ?? -1
            property bool own: Look.current === root.a
            property QtObject held: Look.current
            property int n: root.plain.n
            property int reads: Look.reads
            property int count: root.next()
            property int twice: Look.reads + Look.reads * 10
            Component.onCompleted: console.log(name, label, size, own, held === Look.current, n, reads, count, twice)
        }
    }
    function next() { return ++box.made }
    function add(n, name) {
        for (let i = 0; i < n; i++)
            part.createObject(root, { name: name + i })
    }
    Component.onCompleted: {
        add(5, "none")
        Look.current = root.a
        add(5, "a")
        Look.current = root.b
        add(3, "b")
        root.b.label = "c"
        add(2, "c")
        root.plain.n = 2
        Look.reads = 7
        add(2, "seven")
        Look.current = null
        add(2, "null")
        Qt.quit()
    }
}
