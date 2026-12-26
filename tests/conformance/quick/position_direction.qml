import QtQuick

Item {
    property bool done: false

    Row {
        id: row
        onLayoutDirectionChanged: console.log("row", layoutDirection, effectiveLayoutDirection)
        onEffectiveLayoutDirectionChanged: console.log("row effective", effectiveLayoutDirection)
    }
    Flow {
        id: flow
        onLayoutDirectionChanged: console.log("flow", layoutDirection, effectiveLayoutDirection)
        onEffectiveLayoutDirectionChanged: console.log("flow effective", effectiveLayoutDirection)
    }
    Grid {
        id: grid
        onLayoutDirectionChanged: console.log("grid", layoutDirection, effectiveLayoutDirection, horizontalItemAlignment, effectiveHorizontalItemAlignment)
        onEffectiveLayoutDirectionChanged: console.log("grid effective", effectiveLayoutDirection, effectiveHorizontalItemAlignment)
        onHorizontalAlignmentChanged: console.log("align", horizontalItemAlignment, effectiveHorizontalItemAlignment)
        onEffectiveHorizontalAlignmentChanged: console.log("align effective", effectiveHorizontalItemAlignment)
    }
    Component.onCompleted: {
        for (const o of [row, flow, grid])
            o.layoutDirection = Qt.RightToLeft
        grid.horizontalItemAlignment = Grid.AlignHCenter
        grid.layoutDirection = Qt.LeftToRight
        grid.horizontalItemAlignment = Grid.AlignRight
        grid.layoutDirection = Qt.RightToLeft
        console.log("right", grid.horizontalItemAlignment, grid.effectiveHorizontalItemAlignment)
        grid.horizontalItemAlignment = Grid.AlignLeft
        grid.horizontalItemAlignment = Grid.AlignRight
        grid.layoutDirection = Qt.LeftToRight
        done = true
    }
}
