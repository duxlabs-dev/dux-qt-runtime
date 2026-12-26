import QtQuick

Item {
    property string word: "outer"
    component Tile: Item { property string captured: word }
    Item {
        id: holder
        property string word: "middle"
        Tile { id: tile }
    }

    Component.onCompleted: {
        console.log(tile.captured)
        Qt.quit()
    }
}
