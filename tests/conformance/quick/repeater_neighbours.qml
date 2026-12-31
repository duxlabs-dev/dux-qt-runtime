import QtQuick

// Where items go among the children when rows come, go and move, and what handlers see.
Item {
    id: root
    property bool done: false
    property int n: 0
    function names(p) {
        const s = []
        for (let i = 0; i < p.children.length; i++) s.push(p.children[i].objectName || "?")
        return s.join(" ")
    }
    function rows(r) {
        const s = []
        for (let i = 0; i < r.count; i++) { const o = r.itemAt(i); s.push(o ? o.objectName + ":" + o.index : "-") }
        return s.join(" ")
    }
    function show(what) { console.log(what + ":", names(two), "|", rows(first), "|", rows(second)) }

    component Named: Item { required property int index; required property string t; objectName: t }
    ListModel { id: list }

    Item {
        id: two
        Item { objectName: "A" }
        Repeater {
            id: first
            objectName: "R1"; model: list
            delegate: Named {}
            onItemAdded: (i, o) => console.log("added", i, o.objectName, itemAt(i) === o)
            onItemRemoved: (i, o) => console.log("removed", i, o.objectName, "now", root.rows(first))
        }
        Item { objectName: "B" }
        Repeater { id: second; objectName: "R2"; model: list; delegate: Named {} }
        Item { objectName: "C" }
    }
    Item {
        id: ints
        Repeater { id: fourth; objectName: "R4"; model: root.n; Item { required property int index; objectName: "i" + index } }
    }

    Component.onCompleted: {
        for (let i = 0; i < 6; i++) list.append({ t: "r" + i })
        show("append")
        list.insert(2, { t: "in" }); list.insert(0, { t: "first" }); list.insert(list.count, { t: "last" })
        show("insert")
        list.move(1, 5, 2)
        show("down")
        list.move(5, 0, 3)
        show("up")
        list.remove(3, 2); list.remove(0)
        show("remove")
        list.remove(list.count - 1); list.append({ t: "z" })
        show("end")
        const lent = first.itemAt(1)
        lent.parent = ints
        show("lent")
        list.remove(0)
        list.remove(0)
        show("returned")
        console.log(names(ints))
        list.clear()
        show("clear")
        list.append({ t: "a" }); list.append({ t: "b" })
        show("again")

        for (const n of [3, 5, 1, 0, 2]) {
            root.n = n
            console.log("ints:", names(ints), "|", rows(fourth))
        }
        root.done = true
    }
}
