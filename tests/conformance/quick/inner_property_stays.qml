import QtQuick

// What an item written inside of another refers to stays as long as the whole does, and no longer.
Item {
    id: root
    property var gone: ({})
    property var held: []
    property int turns
    property int more: 5

    Component { id: kid; Item { property Item knows; Component.onDestruction: root.gone[objectName] = true } }
    Component {
        id: panel
        Item {
            id: whole
            property alias part: inner.other
            property Item mine: inner
            property var table: new WeakMap()
            Item { Item { id: inner; property Item up: whole; property Item other; property Item own } }
            Component.onCompleted: {
                inner.own = kid.createObject(null, { objectName: "own of " + objectName, knows: whole })
                KeyNavigation.right = inner.own
                table.set(inner, { whole })
            }
            Component.onDestruction: root.gone[objectName] = true
        }
    }
    Item { id: shown }

    function make(name) {
        const o = panel.createObject(null, { objectName: name })
        o.part = kid.createObject(null, { objectName: "part of " + name })
        return o
    }
    function parts() { return [...held, ...shown.children].map(o => o.part?.objectName).join(", ") }

    Component.onCompleted: {
        make("dropped")
        held = [make("held")]
        shown.children.push(make("shown"))
        for (let i = 0; i < 300; i++) kid.createObject(null, { objectName: "unheld" })
    }
    // `gc()` does nothing here, so that it takes some garbage.
    Timer {
        interval: 1; repeat: true; running: true
        onTriggered: {
            gc()
            for (let i = 0; i < 20000; i++) ({ i: [i] })
            if (root.gone.unheld) root.more--
            if (root.more && ++root.turns < 300) return
            console.log(parts())
            console.log("gone:", Object.keys(root.gone).sort().join(", "))
            Qt.quit()
        }
    }
}
