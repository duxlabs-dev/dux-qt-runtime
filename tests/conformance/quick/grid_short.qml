import QtQuick

// A first line that isn't full: one gap after its last item, none for the cells that stay empty.
Item {
    component Cell: Item { width: 20; height: 10 }
    Grid { columns: 7; spacing: 8; Cell {} Cell { visible: false } Cell {} Cell {} }
    Grid { columns: 7; spacing: 8; Cell {} }
    Grid { columns: 5; rows: 3; spacing: 8; Cell {} Cell {} }
    Grid { columns: 3; rows: 5; spacing: 8; Cell {} Cell {} Cell {} Cell {} }
    Grid { rows: 5; spacing: 8; flow: Grid.TopToBottom; Cell {} Cell {} Cell {} }
    Grid { columns: 6; rows: 6; spacing: 8; flow: Grid.TopToBottom; Cell {} Cell {} Cell {} }
    Grid { columns: 3; spacing: 8; Cell {} Cell {} Cell {} }

    Component.onCompleted: {
        for (const grid of children) {
            grid.forceLayout()
            console.log(grid.implicitWidth, grid.implicitHeight)
        }
        Qt.quit()
    }
}
