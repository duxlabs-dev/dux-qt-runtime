import QtQuick
import QtQuick.Controls

Item {
    SwipeView {
        id: view
        width: 120; height: 80
        Item { id: a }
        Item { id: b }
        Item { id: c }
    }
    Component.onCompleted: {
        console.log(view.count, view.currentIndex, a.SwipeView.isCurrentItem, b.SwipeView.isNextItem)
        view.incrementCurrentIndex()
        console.log(view.currentItem === b, a.SwipeView.isPreviousItem, c.SwipeView.index)
        view.decrementCurrentIndex()
        console.log(view.currentIndex, view.horizontal, view.vertical)
        Qt.quit()
    }
}
