import QtQuick

Item {
    width: 120
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    Item { id: box; width: 20; anchors.left: parent.left; anchors.leftMargin: 3 }

    Component.onCompleted: {
        console.log(box.x)
        LayoutMirroring.enabled = false
        console.log(box.x)
        Qt.quit()
    }
}
