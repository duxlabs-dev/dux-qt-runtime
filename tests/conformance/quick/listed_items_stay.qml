import QtQuick

// What only a list property holds stays, until it leaves the list or the list goes.
Item {
    id: root
    property list<Item> made
    property list<Item> given
    property list<var> mixed: [make("bound")]
    property var gone: ({})
    property int turns
    property int more: 5
    property var panel

    Component { id: kid; Item { Component.onDestruction: root.gone[objectName] = true } }
    Component { id: holder; Item { property list<Item> own } }
    Component {
        id: panels
        Item { id: whole; property alias part: inner; Item { id: inner; property Item up: whole; property list<Item> own } }
    }

    function make(name) { return kid.createObject(null, { objectName: name }) }
    function unheld() { for (let i = 0; i < 300; i++) make("unheld") }
    function panelPart() {
        const part = panels.createObject(null).part
        part.own.push(make("first"))
        return part
    }
    function names(list) { return Array.from(list, o => o?.objectName).join(" ") }

    Component.onCompleted: {
        made.push(make("pushed"), make("cut"), make("replaced"), make("popped"))
        made.pop()
        made[2] = make("set")
        made.splice(1, 1)
        given = [make("before")]
        given = [make("given"), make("twice")]
        given.push(given[1])
        given.pop()
        mixed.push(make("mixed"), 1, make("mixed out"), make("mixed last"))
        mixed.splice(3, 1)
        for (const owner of [null, root]) {
            const o = holder.createObject(owner)
            o.own.push(make(owner ? "in an item's" : "in a script's"))
            if (owner) o.destroy()
        }
        // No script has the panel when the second one comes, but it has it again after that.
        const part = panelPart()
        unheld()
        for (let i = 0; i < 300000; i++) ({ i: [i] })
        part.own.push(make("second"))
        panel = part.up
        unheld()
    }
    // `gc()` does nothing here, so that it takes some garbage.
    Timer {
        interval: 1; repeat: true; running: true
        onTriggered: {
            gc()
            for (let i = 0; i < 20000; i++) ({ i: [i] })
            if (root.gone.unheld) root.more--
            if (root.more && ++root.turns < 300) return
            console.log(names(made), "-", names(given), "-", names(panel.part.own), "-", names(mixed))
            console.log("gone:", Object.keys(root.gone).sort().join(", "))
            Qt.quit()
        }
    }
}
