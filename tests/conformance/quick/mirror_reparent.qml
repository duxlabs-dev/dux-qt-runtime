import QtQuick

Item {
    Item { id: left }
    Item {
        id: right
        LayoutMirroring.enabled: true
        LayoutMirroring.childrenInherit: true
    }
    Item {
        id: holder
        width: 100
        Item { id: child; width: 30; anchors.left: parent.left }
    }
    Component.onCompleted: {
        for (const p of [left, right, left, null]) {
            holder.parent = p
            console.log(child.LayoutMirroring.enabled, child.x)
        }
        Qt.quit()
    }
}
