import QtQuick
import QtQuick.Controls.Basic

// The contentData of a finished pane is the data of its content item. What a finished view or container gets is shown
// and counted.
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

    ScrollView { id: scroll; width: 50; height: 50; Item { objectName: "0"; implicitWidth: 80; implicitHeight: 90 } }
    Container { id: container; contentItem: Item { Item { objectName: "its own" } } Item { objectName: "0" } }
    SwipeView { id: swipe; Item { objectName: "0" } }
    TabBar { id: tabs; TabButton { objectName: "0"; text: "0" } }
    Component { id: tab; TabButton { text: "tab" } }
    Container { id: emptied; contentItem: Item { } }
    Container { id: filled; contentItem: Item { } }
    // Its handler takes the only item or adds it back. Changes inside a handler are heard of at once.
    Item { id: page0 }
    Container {
        id: flipped
        contentItem: Item { }
        property bool changing: false
        property int calls: 0
        onCountChanged: {
            if (changing || calls++ > 50) return
            changing = true
            if (count) takeItem(0); else addItem(page0)
            changing = false
        }
    }
    Container { id: same; contentItem: Item { } Item { id: stays; objectName: "stays"; property int told; onParentChanged: { told++; if (!parent) same.addItem(stays) } } }
    // Read before what they declare is there.
    Pane { id: paneEarly; property int n: contentChildren.length; Item { } Popup { } Item { } }
    ScrollView { id: viewEarly; property int n: contentChildren.length; Item { } }
    ScrollView { id: viewOwn; property int n: contentChildren.length; Flickable { Item { } Item { } } }
    SwipeView { id: swipeEarly; property int n: contentChildren.length; Item { } Item { } }
    Item { id: spare }
    // One that is there twice counts once.
    Container { id: twice; contentItem: Item { } contentData: [twin, spare, twin] }
    Item { id: twin; objectName: "twin" }
    Control { id: listed; property int a; property int b; property bool c; property list<Item> own }

    Container { id: repeated; contentItem: Item { } Repeater { id: rows; model: 0 } }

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
        for (const c of [scroll, container, swipe, tabs]) {
            let heard = 0
            c.contentChildrenChanged.connect(() => heard++)
            const of = c === tabs ? tab : kid, told = () => console.log(names(c.contentChildren), c.count, heard)
            told()
            const pushed = make("1", of)
            if (c === scroll)
                c.contentData = [pushed]
            else
                c.contentData.push(pushed)
            console.log(pushed.parent !== null, pushed.visible)
            told()
            c.contentChildren.push(make("2", of))
            told()
            if (c === scroll)
                continue
            c.contentData.push(make("t", thing))
            c.addItem(make("3", of))
            of.createObject(c.contentItem, { objectName: "4" })
            told()
            c.removeItem(c.itemAt(0))
            told()
        }
        // Its handlers can change it again.
        emptied.contentChildrenChanged.connect(() => { if (emptied.count === 1) emptied.takeItem(0) })
        emptied.addItem(make("1"))
        filled.contentChildrenChanged.connect(() => { if (filled.count < 3) filled.addItem(make(filled.count + 1)) })
        filled.addItem(make("1"))
        console.log(names(emptied.contentChildren), emptied.count, names(filled.contentChildren), filled.count)
        flipped.addItem(page0)
        console.log(flipped.count, flipped.contentChildren.length, flipped.calls)
        // Assigned contentData only adds.
        stays.told = 0
        same.contentData = [stays]
        console.log(names(same.contentChildren), stays.told)
        same.contentData = [make("1"), stays]
        console.log(names(same.contentChildren), stays.told)
        const early = [paneEarly, viewEarly, viewOwn, swipeEarly]
        console.log(early.map(c => c.n))
        make("new").parent = paneEarly.contentItem
        make("new").parent = viewEarly.contentItem.contentItem
        console.log(early.map(c => c.n))
        // Without its items, which are there still but nowhere.
        for (const c of [swipeEarly, paneEarly]) {
            const was = c.contentChildren[0]
            c.contentChildren = []
            console.log(c.n, was.parent)
        }
        // Another content item, and the first one again.
        let heard = 0
        pane.contentChildrenChanged.connect(() => heard++)
        const first = pane.contentItem
        pane.contentItem = spare
        pane.contentItem = first
        const replaced = heard
        make("in").parent = first
        console.log(replaced, heard - replaced)
        // A list that is held has what was added since.
        const held = twice.contentChildren
        console.log(names(held), twice.count)
        twice.addItem(make("1"))
        twice.takeItem(0)
        console.log(names(held), twice.count)
        // A Repeater isn't an item, but is there once too.
        repeated.addItem(rows)
        repeated.insertItem(0, rows)
        console.log(repeated.contentData.length)
        // A list of a document's own.
        listed.own.push(make("1"))
        console.log(names(listed.own))
        Qt.quit()
    }
}
