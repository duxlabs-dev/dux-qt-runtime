import QtQuick

Item {
    id: root
    width: 100
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    Item {
        id: a
        width: 20
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: 6
        Item { id: b; width: 5; anchors.right: parent.right }
    }
    function dump() {
        console.log(a.LayoutMirroring.enabled,a.LayoutMirroring.childrenInherit,a.x,b.LayoutMirroring.enabled,b.x)
    }
    Component.onCompleted: {
        dump()
        a.LayoutMirroring.enabled = false
        dump()
        a.LayoutMirroring.childrenInherit = true
        dump()
        a.LayoutMirroring.enabled = undefined
        dump()
        LayoutMirroring.enabled = false
        dump()
        Qt.quit()
    }
}
