import QtQuick

Item {
    Item {
        id: a; x: 20; y: 30
        Item { id: leaf; x: 5; y: 7; width: 10; height: 8 }
    }
    Item { id: b; x: 4; y: 6 }
    states: State {
        name: "other"
        ParentChange { target: leaf; parent: b }
    }

    Component.onCompleted: {
        console.log(leaf.parent === a, leaf.x, leaf.y)
        state = "other"
        console.log(leaf.parent === b, leaf.x, leaf.y)
        state = ""
        console.log(leaf.parent === a, leaf.x, leaf.y)
        Qt.quit()
    }
}
