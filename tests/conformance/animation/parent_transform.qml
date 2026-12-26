import QtQuick

Item {
    Item {
        id: a
        scale: 2; x: 10; y: 30
        Item { id: leaf; x: 5; y: 6; width: 10; height: 8 }
    }
    Item { id: b; x: 4; y: 6; rotation: 90 }
    states: State {
        name: "move"
        ParentChange { target: leaf; parent: b }
    }
    Component.onCompleted: {
        state = "move"
        console.log(leaf.parent === b, Math.round(leaf.x), Math.round(leaf.y), leaf.scale, Math.round(leaf.rotation))
        state = ""
        console.log(leaf.parent === a, Math.round(leaf.x), Math.round(leaf.y), leaf.scale, Math.round(leaf.rotation))
        Qt.quit()
    }
}
