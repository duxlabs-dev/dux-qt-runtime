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
    ObjectModel { id: model; Item { } }
    SwipeView { id: shown; Repeater { model: model } }
    Component { id: kid; Item { } }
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
        a.parent = layer
        shown.addItem(kid.createObject(null))
        console.log(shown.count, a.parent === layer)
        Qt.quit()
    }
}
