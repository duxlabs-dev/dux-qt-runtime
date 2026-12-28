import QtQuick

Item {
    id: root
    width: 100
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    Item {
        id: a
        width: 10
        anchors.left: parent.left
        anchors.leftMargin: 3
        Accessible.role: Accessible.ListItem
        Accessible.name: "Calendar"
        EnterKey.type: Qt.EnterKeySearch
    }
    Item {
        id: b
        anchors.fill: parent
        anchors.leftMargin: 6
        anchors.rightMargin: 8
    }
    function dump() {
        console.log(a.LayoutMirroring.enabled,a.x,b.x,b.width)
    }
    Component.onCompleted: {
        console.log(a.Accessible.role,a.Accessible.name,a.Accessible.focusable,a.Accessible.selectable,a.EnterKey.type)
        dump()
        LayoutMirroring.enabled = false
        dump()
        a.LayoutMirroring.enabled = true
        dump()
        a.LayoutMirroring.enabled = undefined
        dump()
        Qt.quit()
    }
}
