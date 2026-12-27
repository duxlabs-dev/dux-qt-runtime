import QtQuick

// Views make their delegates anew when the layout direction they inherit turns.
Item {
    id: root
    width: 100
    height: 100
    LayoutMirroring.childrenInherit: true

    component Cell: Item {
        required property int index
        property string owner
        width: 10
        height: 10
        Component.onCompleted: console.log("made", owner, index)
        Component.onDestruction: console.log("gone", owner)
    }

    ListView {
        id: down; anchors.fill: parent; model: 2; delegate: Cell { owner: "down" }
        onEffectiveLayoutDirectionChanged: console.log("down turned")
    }
    ListView {
        id: across; anchors.fill: parent; orientation: Qt.Horizontal; model: 2; delegate: Cell { owner: "across" }
        onEffectiveLayoutDirectionChanged: console.log("across turned")
    }
    GridView {
        id: grid; anchors.fill: parent; model: 2; delegate: Cell { owner: "grid" }
        onEffectiveLayoutDirectionChanged: console.log("grid turned")
    }

    function settle(what) {
        for (const v of [down, across, grid])
            v.forceLayout()
        console.log("==", what, down.count, across.itemAtIndex(1)?.x, grid.itemAtIndex(1)?.x)
    }

    Component.onCompleted: {
        settle("start")
        root.LayoutMirroring.enabled = true
        settle("mirrored")
        root.LayoutMirroring.enabled = false
        settle("back")
        across.layoutDirection = grid.layoutDirection = down.layoutDirection = Qt.RightToLeft
        settle("right to left")
        Qt.callLater(Qt.quit)
    }
}
