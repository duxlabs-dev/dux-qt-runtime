import QtQuick

Item {
    Item { id: a }
    function dump() {
        console.log(LayoutMirroring.enabled,LayoutMirroring.childrenInherit,a.LayoutMirroring.enabled)
    }
    Component.onCompleted: {
        a.LayoutMirroring.enabled = true
        dump()
        a.LayoutMirroring.enabled = undefined
        dump()
        LayoutMirroring.childrenInherit = true
        dump()
        a.LayoutMirroring.enabled = true
        a.LayoutMirroring.enabled = undefined
        dump()
        LayoutMirroring.enabled = true
        a.LayoutMirroring.enabled = false
        dump()
        a.LayoutMirroring.enabled = undefined
        dump()
        Qt.quit()
    }
}
