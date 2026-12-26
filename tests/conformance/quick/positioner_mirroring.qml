import QtQuick
Item {
    id: root
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true
    property bool ready: false
    Row {
        id: row; width: 100
        onEffectiveLayoutDirectionChanged: if (root.ready) console.log("turn", effectiveLayoutDirection, first.x)
        Item { id: first; width: 10; height: 10 }
        Item { width: 20; height: 10 }
    }
    Grid {
        id: grid; width: 100; columns: 2
        Item { id: cell; width: 12; height: 10 }
        Item { width: 20; height: 10 }
    }
    Flow {
        id: flow; width: 100; layoutDirection: Qt.RightToLeft
        Item { id: chip; width: 8; height: 10 }
    }
    Item { id: other }
    function report() {
        console.log(row.effectiveLayoutDirection, first.x, grid.effectiveLayoutDirection,
                    grid.effectiveHorizontalItemAlignment, cell.x, flow.effectiveLayoutDirection, chip.x)
    }
    Component.onCompleted: {
        ready = true
        report()
        row.layoutDirection = Qt.RightToLeft
        report()
        LayoutMirroring.enabled = false
        report()
        LayoutMirroring.enabled = true
        other.LayoutMirroring.enabled = false
        other.LayoutMirroring.childrenInherit = true
        row.parent = other
        report()
        Qt.quit()
    }
}
