import QtQuick

Item {
    Item { id: holder; x: 8; y: 9 }
    Item { id: leaf; x: 5; y: 6; width: 7 }
    states: State {
        name: "new"
        ParentChange { target: leaf; parent: holder; x: 10; y: 20; width: 90 }
    }

    Component.onCompleted: {
        state = "new"
        console.log(leaf.parent === holder, leaf.x, leaf.y, leaf.width)
        state = ""
        console.log(leaf.parent === this, leaf.x, leaf.y, leaf.width)
        Qt.quit()
    }
}
