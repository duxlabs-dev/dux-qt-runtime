import QtQuick
import QtQuick.Controls.Basic

// The contentData of a finished pane is the data of its content item.
Item {
    id: root
    Component { id: kid; Item { implicitWidth: 30; implicitHeight: 20 } }
    Component { id: thing; Timer { } }
    Pane { id: pane }
    Pane { id: other }
    Page { id: page; Item { objectName: "declared" } Timer { objectName: "timer" } Popup { objectName: "popup" } }
    GroupBox { id: box; title: "x" }
    Popup { id: popup }
    Pane {
        id: handled
        property bool pops
        contentItem: Item {
            objectName: "content"
            onChildrenChanged: if (handled.pops) { handled.pops = false; handled.contentData.pop() }
        }
    }

    function make(name, of = kid) { return of.createObject(null, { objectName: name }) }
    function names(list) { return `[${Array.from(list, o => o.objectName).join()}]` }
    function all(c) { return names(c.contentData) + names(c.contentChildren) + names(c.contentItem.data) }
    Component.onCompleted: {
        for (const c of [pane, page, box, popup]) {
            const a = make("a"), b = make("b")
            c.contentData.push(a)
            const size = `${c.implicitContentWidth}x${c.implicitContentHeight}`
            c.contentData.push(b, make("t", thing))
            console.log(all(c), size)
            c.contentData.pop()
            console.log(all(c), b.parent)
            c.contentData = [b]
            console.log(all(c), a.parent, b.parent === c.contentItem)
            try { c.contentData.unshift(a) } catch (e) { console.log(e.name, all(c)) }
        }
        other.contentData.push(pane.contentData[0])
        console.log(all(pane), all(other))
        pane.contentData = other.contentData
        console.log(all(pane), all(other))
        handled.contentData = [make("1")]
        handled.pops = true
        handled.contentData = [make("2"), make("3")]
        console.log(all(handled))
        const now = make("now"), was = handled.contentItem
        make("inside").parent = now
        handled.contentItem = now
        handled.contentData.push(make("later"))
        console.log(all(handled), names(was.data))
        Qt.quit()
    }
}
