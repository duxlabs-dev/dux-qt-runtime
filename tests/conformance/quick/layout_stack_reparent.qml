import QtQuick
import QtQuick.Layouts
Item {
    StackLayout {
        id: views
        width: 84; height: 36
        Item { id: a }
        Item { id: b }
        Item { id: c }
    }
    function show() {
        views.ensurePolished()
        console.log(views.count, views.currentIndex, a.StackLayout.index,
                    b.StackLayout.index, b.StackLayout.isCurrentItem, b.visible, c.visible)
    }
    Component.onCompleted: {
        views.currentIndex = 1
        show()
        a.parent = null
        show()
        b.parent = null
        show()
        Qt.quit()
    }
}
