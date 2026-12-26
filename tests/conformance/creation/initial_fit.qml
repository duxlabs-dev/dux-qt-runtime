import QtQuick

// createObject gives nothing when a value doesn't fit, after completing the object. Names it doesn't know don't matter.
Item {
    id: root
    property int k: 0

    component Made: Item {
        property int n: 1
        property real d: 1
        property bool b
        property var g: null
        property font f
        property Item it
        signal done()
        Component.onCompleted: console.log("made")
        Component.onDestruction: console.log("gone")
    }

    Component { id: make; Made {} }
    Component { id: needy; Item { required property int q; required property int r; Component.onCompleted: console.log("needy", q, r) } }

    function give(values) {
        let o = make.createObject(root, values)
        let name = Object.keys(values)[0]
        console.log(name, typeof values[name], !!o, o && typeof o[name] != "function" && typeof o[name] != "object" ? o[name] : "")
    }

    Component.onCompleted: {
        for (let v of [{ nope: 3 }, { "a.b": 3 }, { "n.": 3 }, { ".n": 3 }, { "f..bold": 3 }, { "anchors.nope": 3 },
                { "anchors.margins": "q" }, { "g.x": 3 }, { "n.x": 3 }, { "it.x": 3 }, { "f.bold": true }, { "f.nope": 3 },
                { "f.pixelSize": "x" }, { "parent.nope": 3 }, { it: null }, { it: 3 }, { it: root }, { onDone: 3 }, { onNope: 3 },
                { onWidthChanged: 3 }, { done: 3 }, { children: 3 }])
            give(v)
        for (let v of [3, 1.5, "4", "q", "", " 5 ", "0x10", true, null, undefined, [2], {}, root, NaN]) {
            give({ n: v })
            give({ d: v })
            give({ b: v })
            give({ width: v })
        }
        let o = make.createObject(root, { n: Qt.binding(() => root.k + 2) })
        k = 3
        console.log(o.n)
        o = needy.createObject(root, { q: "x", r: 1 })
        console.log(o)
        o = needy.createObject(root, { q: 1, r: 2, "q.x": 3 })
        console.log(o)
        Qt.quit()
    }
}
