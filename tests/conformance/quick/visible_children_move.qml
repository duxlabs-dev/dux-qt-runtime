import QtQuick

// A binding on visibleChildren follows children that are moved, made, destroyed and written as a list.
Item {
    id: root

    function names(item) { return Array.from(item.visibleChildren, c => c.objectName).join("") }
    function run(what, change) { console.log("--", what); change(); console.log(left.shown, right.shown) }

    component Told: Item {
        property string shown: root.names(this)
        onVisibleChildrenChanged: console.log(objectName, "shows", root.names(this))
    }

    Told { id: left; objectName: "left"; Item { id: a; objectName: "a" } Item { id: b; objectName: "b"; visible: false } Item { id: c; objectName: "c" } }
    Told { id: right; objectName: "right" }
    Item {
        id: hiding
        property Item next: null
        property string shown: root.names(this)
        onChildrenChanged: if (next) next.visible = false
        Item { id: d; objectName: "d" }
        Item { objectName: "e" }
    }
    Item { id: hidden; visible: false }
    Item { id: silent }
    Component { id: one; Item { objectName: "n" } }

    // Each row looks for the last one shown, as those of a list do for their corners.
    Column {
        id: column
        property int count: visibleChildren.length
        function last() { for (let i = visibleChildren.length - 1; i >= 0; i--) if (visibleChildren[i].row) return visibleChildren[i] }
        Repeater {
            id: rows
            model: ListModel { id: list }
            Item { required property int index; readonly property bool row: true; readonly property bool last: column.last() === this; visible: index !== 2 }
        }
    }
    function say(what) {
        let s = ""
        for (let i = 0; i < rows.count; i++) s += rows.itemAt(i).last ? "L" : "."
        console.log(what, column.count, s)
    }

    Component.onCompleted: {
        run("move", () => c.parent = right)
        run("move one that is hidden", () => b.parent = right)
        run("to a hidden parent", () => a.parent = hidden)
        run("back", () => a.parent = left)
        run("out", () => a.parent = null)
        run("in", () => a.parent = left)
        run("to where nobody listens", () => a.parent = silent)
        run("back", () => a.parent = left)
        run("a list", () => right.children = [a])
        hiding.next = d; d.parent = silent
        console.log("hidden on the way out", hiding.shown)
        run("made", () => { one.createObject(left).destroy() })

        list.append([{}, {}, {}, {}]); say("rows")
        list.append({}); say("one more")
        list.remove(3, 2); say("two gone")
        rows.model = 2; say("others")
        rows.model = 0; say("none")
        later.start()
    }
    Timer { id: later; interval: 1; onTriggered: { root.run("destroyed", () => a.parent = silent); Qt.quit() } }
}
