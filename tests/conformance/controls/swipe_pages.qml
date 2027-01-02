import QtQuick
import QtQuick.Controls
import QtQml.Models

Item {
    SwipeView {
        id: view
        width: 120; height: 80
        Item { id: a }
        Item { id: b }
        Item { id: c }
    }
    // As large as its current page.
    SwipeView {
        id: sized
        padding: 5
        Item { implicitWidth: 50; implicitHeight: 20 }
        Item { id: big; implicitWidth: 30; implicitHeight: 60 }
    }
    // Its handler has it arranged again.
    SwipeView {
        id: moving
        Item { implicitWidth: 50 }
        Item { implicitWidth: 90 }
        onCurrentItemChanged: if (currentIndex === 1) moveItem(0, 0)
    }
    ObjectModel { id: model; Item { } }
    SwipeView { id: shown; Repeater { model: model } }
    Component { id: kid; Item { } }
    Component { id: tab; TabButton { } }
    // The rows of a Repeater stay together and in their order, before what is declared after it.
    ListModel { id: rows; ListElement { n: "a" } ListElement { n: "b" } ListElement { n: "c" } }
    TabBar { id: tabs; Repeater { model: rows; TabButton { required property string n; objectName: n } } TabButton { objectName: "+" } }
    ObjectModel { id: pages; Item { objectName: "a" } Item { objectName: "b" } }
    SwipeView { id: paged; Repeater { model: pages } Item { objectName: "z" } }
    // Places count only items, and a popup is none.
    SwipeView { id: mixed; Popup { } Timer { } Item { id: first; objectName: "a" } Repeater { model: 1; Item { objectName: "r" } } Item { objectName: "b" } }
    TabBar { id: latest; onCountChanged: currentIndex = count - 1; TabButton { objectName: "a" } }
    TabBar { id: closing; TabButton { objectName: "a" } TabButton { objectName: "b" } TabButton { objectName: "c" } TabButton { objectName: "d" } TabButton { objectName: "e" } }
    SwipeView { id: gone; Item { objectName: "a" } Item { id: one; objectName: "b" } Item { objectName: "c" } }
    SwipeView { id: brief }
    TabBar { id: third; width: 100; currentIndex: 2; Repeater { model: 3; TabButton { } } }
    // The handler hears of the page that is current by then, and can add one.
    SwipeView {
        id: answering
        property bool adds
        property var heard: []
        onCurrentIndexChanged: {
            heard.push(currentIndex + currentItem?.objectName)
            if (adds) { adds = false; addItem(kid.createObject(null, { objectName: "n" })) }
        }
        Item { objectName: "a" } Item { objectName: "b" } Item { objectName: "c" } Item { objectName: "d" }
    }
    Menu {
        id: menu
        Menu { title: "sub" }
        MenuItem { text: "a" }
        MenuItem { text: "b" }
        function names() { return Array.from({ length: count }, (_, i) => menuAt(i)?.title ?? itemAt(i).text).join() }
    }
    function named(name, of = kid) { return of.createObject(null, { objectName: name }) }
    function names(c) { return Array.from({ length: c.count }, (_, i) => c.itemAt(i).objectName).join() }
    function state(c) { return `${c.currentIndex} ${c.currentItem?.objectName} ${names(c)} ${c.contentChildren.length}` }
    Item { id: layer }
    function size() { return [sized.contentWidth, sized.contentHeight, sized.implicitWidth, sized.height].join() }
    Component.onCompleted: {
        console.log(view.count, view.currentIndex, a.SwipeView.isCurrentItem, b.SwipeView.isNextItem)
        view.incrementCurrentIndex()
        console.log(view.currentItem === b, a.SwipeView.isPreviousItem, c.SwipeView.index)
        view.decrementCurrentIndex()
        console.log(view.currentIndex, view.horizontal, view.vertical)
        console.log(size())
        sized.currentIndex = 1
        console.log(size())
        big.implicitWidth = 70
        console.log(size())
        moving.currentIndex = 1
        console.log(moving.contentWidth)
        const counts = [shown.count]
        for (let i = 0; i < 2; i++) {
            model.append(kid.createObject(layer))
            counts.push(shown.count)
        }
        console.log(counts)
        // A page that got another parent stays there.
        shown.addItem(view.itemAt(0))
        view.addItem(kid.createObject(null))
        console.log(view.count, shown.count, a.parent === shown.contentItem || a.parent === shown.contentItem.contentItem)
        // A page that stays in its place keeps the size a script gave it.
        b.width = 7
        view.addItem(kid.createObject(null))
        console.log(b.width, b.SwipeView.index, view.itemAt(view.count - 1).width)
        a.parent = layer
        shown.addItem(kid.createObject(null))
        console.log(shown.count, a.parent === layer)
        const order = []
        for (const change of [() => {}, () => rows.move(2, 0, 1), () => rows.append({ n: "d" }), () => rows.insert(0, { n: "e" }), () => { rows.clear(); rows.append({ n: "f" }) }]) {
            change()
            order.push(names(tabs))
        }
        console.log(order.join(" "))
        order.length = 0
        for (const change of [() => {}, () => pages.insert(0, named("n")), () => pages.move(0, 2, 1), () => pages.remove(0)]) {
            change()
            order.push(names(paged))
        }
        console.log(order.join(" "))
        console.log(state(mixed), mixed.currentItem === first)
        mixed.insertItem(1, named("x"))
        console.log(state(mixed))
        mixed.moveItem(3, 0)
        console.log(state(mixed))
        latest.addItem(named("b", tab))
        console.log(state(latest), latest.itemAt(1).checked)
        // The one before the current one comes next.
        closing.currentIndex = 2
        for (const at of [2, 0, 0, 1]) {
            closing.takeItem(at)
            console.log(state(closing))
        }
        console.log(third.currentIndex, third.currentItem === third.itemAt(2))
        answering.currentIndex = 2
        answering.adds = true
        answering.heard = []
        answering.takeItem(2)
        console.log(state(answering), answering.heard)
        order.length = 0
        for (const [from, to] of [[0, 2], [2, 1]]) {
            menu.moveItem(from, to)
            order.push(menu.names())
        }
        console.log(order.join(" "))
        one.destroy()
        kid.createObject(brief.contentItem).destroy()
        later.start()
    }
    Timer {
        id: later
        interval: 50
        onTriggered: {
            console.log(state(gone), brief.count, brief.contentChildren.length)
            gone.itemAt(0).destroy()
            last.start()
        }
    }
    Timer {
        id: last
        interval: 50
        onTriggered: {
            console.log(state(gone))
            Qt.quit()
        }
    }
}
