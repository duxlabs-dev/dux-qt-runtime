import QtQuick

Item {
    onVisibleChildrenChanged: console.log("visible", visibleChildren.length)
    Item { visible: { console.log("first"); return false } }
    Item { visible: { console.log("second"); return false } }
    Component.onCompleted: {
        console.log("done", visibleChildren.length)
        Qt.quit()
    }
}
