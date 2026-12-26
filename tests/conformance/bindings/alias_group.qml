import QtQuick

Item {
    property alias gap: child.anchors.leftMargin
    Item { id: child; anchors.left: parent.left }

    Component.onCompleted: {
        gap = 6
        console.log(child.x, child.anchors.leftMargin)
        child.anchors.leftMargin = 9
        console.log(gap, child.x)
        Qt.quit()
    }
}
