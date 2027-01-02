import QtQuick

// A list property keeps its places when an object in it ends, and code can write null into it.
Item {
    id: root
    property list<Item> all
    property list<Item> copy
    property list<var> mixed
    readonly property string first: `${all[0] === null} ${all[0] == null} ${(all[0] ?? root).objectName} ${mixed[0] === null}`
    property bool filled
    property int step
    readonly property var ways: [l => l.shift(), l => l.pop(), l => l.splice(0, 1), l => l.splice(1, 2, null), l => l.unshift(root),
        l => l.reverse(), l => l[0] = null, l => l[0] = l[1], l => l.push(null), l => l.fill(null, 1, 3)]

    property Item none: null
    property list<Item> given: [null]
    property list<Item> bound: [none, root]
    property list<Item> written
    property int told
    readonly property int count: written.length
    readonly property var values: [[null, root], [null, root], [null], [undefined, root], [1, root, "x", {}], [timer, root],
        null, root, 5, root, "x", root, {}, [], [, root]]
    onWrittenChanged: told++

    Component { id: kid; Item { } }
    function show(list) {
        const all = []
        for (const o of list)
            all.push(o === null ? "null" : o.objectName)
        return list.length + " " + [...list].length + " " + all + " " + list.includes(null) + " " + list.map(o => o === list[0])
    }
    Component.onCompleted: {
        console.log(show(given), "|", show(bound))
        none = root
        console.log(show(bound))
        none = null
        console.log(show(bound))
        for (const value of values) {
            written = value
            console.log(show(written), told, count)
        }
        try { written = undefined } catch (e) { console.log(e) }
        children = [null, kid.createObject(root, { objectName: "child" })]
        console.log(show(children))
        written = [null, kid.createObject(null, { objectName: "other" })]
        children = written
        console.log(written.length, show(children))
    }
    function names() { return Array.from(all, o => o === null ? "null" : o.objectName).join() }
    objectName: "root"

    Timer {
        id: timer
        interval: 1; repeat: true; running: true
        onTriggered: {
            if (root.filled) {
                const before = root.names()
                root.ways[root.step++](root.all)
                console.log(before, "->", root.names())
                root.copy = root.all
                console.log(root.first, Array.from(root.copy, o => o === null).join())
                root.filled = false
            } else if (root.step < root.ways.length) {
                root.all = ["a", "b", "c", "d"].map(objectName => kid.createObject(root, { objectName }))
                root.mixed = [root.all[1]]
                root.all[1].destroy()
                root.filled = true
            } else {
                Qt.quit()
            }
        }
    }
}
