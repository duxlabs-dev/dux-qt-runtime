import QtQuick
import QtQml.Models

// What an item shows stays, though nothing else holds it. What isn't shown goes.
Item {
    id: root
    property var gone: ({})
    property int turns
    property int more: 5

    Component { id: kid; Item { Component.onDestruction: root.gone[objectName] = true } }
    Component { id: object; QtObject {} }
    Component { id: knows; Item { property Item other; Component.onDestruction: root.gone[objectName] = true } }
    Component { id: panel; Item { property alias inner: within; Item { id: within } Component.onDestruction: root.gone[objectName] = true } }
    Item { id: a }
    Row { id: row }
    ObjectModel { id: model }
    Component {
        id: selfish
        Item {
            id: self
            property ObjectModel own: ObjectModel { }
            Component.onCompleted: own.append(self)
            Component.onDestruction: root.gone[objectName] = true
        }
    }

    function names(list) { return Array.from(list, o => o?.objectName).join(" ") }

    Component.onCompleted: {
        a.children.push(kid.createObject(null, { objectName: "pushed" }))
        a.data.push(kid.createObject(null, { objectName: "data" }), object.createObject(null, { objectName: "object" }))
        kid.createObject(null, { objectName: "given" }).parent = a
        kid.createObject(null, { objectName: "from the start", parent: a })
        row.children.push(kid.createObject(null, { objectName: "outer" }), kid.createObject(null, { objectName: "second" }))
        row.children[0].children.push(kid.createObject(null, { objectName: "inner" }))
        a.children.push(kid.createObject(null, { objectName: "taken out" }))
        a.children.pop()
        model.append(kid.createObject(null, { objectName: "row" }))
        for (const [name, owner] of [["a script's", null], ["an item's", root]]) {
            const parent = kid.createObject(owner, { objectName: name })
            parent.children.push(kid.createObject(null, { objectName: `in ${name}` }))
            kid.createObject(null, { objectName: `given to ${name}` }).parent = parent
            parent.destroy()
        }
        // They know each other, and nobody else knows them.
        const whole = panel.createObject(null, { objectName: "whole" })
        whole.children.push(knows.createObject(null, { objectName: "child", other: whole }))
        whole.inner.children.push(knows.createObject(null, { objectName: "child of a part", other: whole }))
        selfish.createObject(null, { objectName: "in its own model" })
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
            console.log(names(a.children), "-", names(a.resources), "-", names(row.children), "-", names(row.children[0]?.children ?? []), "-", names(model.children))
            console.log("gone:", Object.keys(root.gone).sort().join(", "))
            Qt.quit()
        }
    }
}
