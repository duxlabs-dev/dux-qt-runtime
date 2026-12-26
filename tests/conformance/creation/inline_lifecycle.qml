import QtQuick

Item {
    component Tile: Item {
        property int n: 2
        onNChanged: console.log("base", n)
        Component.onCompleted: console.log("base complete", n)
        Component.onDestruction: console.log("base destroy", n)
    }
    Tile {
        n: 3
        onNChanged: console.log("instance", n)
        Component.onCompleted: console.log("instance complete")
        Component.onDestruction: console.log("instance destroy")
    }

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
