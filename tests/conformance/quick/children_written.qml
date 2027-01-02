import QtQuick
import QtQml.Models

// Scripts add to the end of an item's lists and cut them there. All else is refused, as is what isn't an object.
Item {
    id: root

    Component { id: item; Item {} }
    Component { id: object; QtObject {} }
    Item { id: a; property int count: children.length; Item { objectName: "1" } Item { objectName: "2" } QtObject { objectName: "q" } }
    Item { id: b; Item { objectName: "x" } }
    property list<Item> plain
    Item {
        id: c
        Item { objectName: "1" } Item { objectName: "2" } Item { objectName: "3" } QtObject { objectName: "q" }
        onChildrenChanged: if (children.length === 2) children[0].parent = b
    }
    Repeater { id: shown; Text { required property Item modelData; text: modelData.objectName } }
    Flickable { id: view; Item { objectName: "1" } }
    ObjectModel { id: model; Item { objectName: "1" } }
    Row { id: row; Repeater { model: 2; Item { width: 5; height: 5 } } }

    function names(list) { return Array.from(list, o => o.objectName || "?").join("") }
    function made(from, name) { return from.createObject(null, { objectName: name }) }
    function step(what, change) {
        let result
        try { result = change() } catch (e) { result = e.name }
        console.log(what, result, "-", names(a.children), names(a.resources), names(a.data), a.count, names(b.children))
    }

    Component.onCompleted: {
        step("push", () => a.children.push(made(item, "3")))
        step("push from another", () => a.children.push(b.children[0]))
        step("push two", () => a.children.push(made(item, "4"), made(item, "5")))
        step("push none", () => a.children.push())
        step("pop", () => a.children.pop().parent)
        step("push to data", () => a.data.push(made(item, "6")))
        step("push an object to data", () => a.data.push(made(object, "r")))
        step("push to resources", () => a.resources.push(made(object, "s")))
        step("push again", () => a.resources.push(a.resources[0]))
        step("pop a resource", () => a.resources.pop().objectName)
        for (const name of ["children", "data", "resources"]) {
            step(name + " shift", () => a[name].shift())
            step(name + " unshift", () => a[name].unshift(made(item, "n")))
            step(name + " splice", () => a[name].splice(0, 1))
            step(name + " splice in", () => a[name].splice(0, 0, made(item, "n"), made(item, "n")))
            step(name + " sort", () => a[name].sort((x, y) => x.objectName < y.objectName ? 1 : -1))
        }
        for (const wrong of [undefined, 3, "text", {}])
            for (const list of [a.children, a.data, a.resources, plain])
                step("push " + wrong, () => list.push(made(item, "n"), wrong))
        console.log(plain.length)
        step("push null", () => a.children.push(null))
        step("push null to data", () => a.data.push(null))
        step("push to visibleChildren", () => a.visibleChildren.push(made(item, "n")))
        step("length too long", () => { a.children.length = 9 })
        step("splice of an array", () => Array.prototype.splice.call(a.children, 0, 1))
        shown.model = a.visibleChildren
        const first = shown.itemAt(0), late = a.data
        step("push beside a view", () => a.children.push(made(item, "8")))
        console.log(shown.count, shown.itemAt(0) === first)
        made(item, "9").parent = a
        step("pop a held one", () => late.pop().objectName)
        step("pop again", () => late.pop().objectName)
        c.children.length = 0
        console.log(names(c.children), names(c.resources), names(b.children))
        step("length", () => { a.children.length = 2 })
        step("length of data", () => { a.data.length = 3 })
        step("length 0", () => { a.data.length = 0 })
        const held = a.data
        step("held", () => { held.push(made(item, "7")); held.push(made(object, "t")); return names(held) })

        a.resources.push(a.children[0])
        step("length of one that is there twice", () => { a.data.length = 1 })
        view.flickableData.push(made(item, "2"))
        view.flickableChildren.push(made(item, "3"))
        console.log(names(view.contentItem.children), view.flickableChildren.pop().objectName, names(view.contentItem.children))
        model.children.push(made(item, "2"), made(item, "3"))
        console.log(model.count, model.children.pop().objectName, names(model.children), model.count)

        // A list that is held has what was added since.
        const lists = [b.data, b.visibleChildren, model.children], held2 = () => lists.map(names).join(" ")
        console.log(held2())
        b.data.push(made(item, "h"), made(object, "u"))
        model.insert(0, made(item, "4"))
        console.log(held2())
        b.children[0].visible = false
        model.move(0, 1, 1)
        console.log(held2())

        row.children.push(item.createObject(null, { width: 7, height: 7 }))
        row.forceLayout()
        console.log(row.width, row.children[3].x)
        row.children.push(row.children[0])
        row.forceLayout()
        console.log(row.width, row.children[3].x)
        Qt.quit()
    }
}
