import QtQuick

// What setSource and incubateObject say of values that don't fit, and what `source` tells.
Item {
    id: root
    property int k: 0
    property string name: "initial_warnings/Part.qml"

    component Made: Item {
        required property int q
        property int w: 1
        Component.onCompleted: console.log("made", q, w)
    }

    Component { id: make; Made {} }
    Loader { id: loader; onStatusChanged: console.log("status", status) }
    Loader { id: written; source: "initial_warnings/Part.qml" }
    Loader { id: bound; source: root.name; active: false }

    function give(values) {
        loader.setSource("initial_warnings/Part.qml", values)
        console.log(Object.keys(values)[0], loader.item?.w)
    }

    Component.onCompleted: {
        console.log(written.source, bound.source)
        for (let v of [{ no: 1, w: 4 }, { "a.b": 2 }, { w: "x" }, { "w.x": 3 }, { "anchors.nope": 4 }, { "parent.nope": 3 },
                { nope: 1, nope2: 2 }, { w: Qt.binding(() => root.k + 5) }])
            give(v)
        console.log(loader.source.toString().endsWith("/conformance/creation/initial_warnings/Part.qml"))
        loader.source = "initial_warnings/Part.qml"
        console.log(loader.source)
        loader.setSource("initial_warnings/Part.qml", 5)
        loader.setSource("initial_warnings/Needy.qml", { q: "x" })
        console.log(!!loader.item)
        try { loader.setSource() } catch (e) { console.log(e) }
        loader.source = "initial_warnings/Part.qml"
        loader.sourceComponent = null
        console.log(loader.status, !!loader.item)

        let i = make.incubateObject(root, { q: 2, no: 1, "a.b": 3, w: 7 }, Qt.Synchronous)
        console.log(i.status, i.object.w)
        Qt.quit()
    }
}
