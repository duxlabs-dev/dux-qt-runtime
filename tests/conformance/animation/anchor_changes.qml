import QtQuick

Item {
    width: 120; height: 60
    Item { id: child; width: 20; anchors.left: parent.left; anchors.margins: 4 }
    states: State {
        name: "end"
        AnchorChanges { target: child; anchors.left: undefined; anchors.right: child.parent.right }
    }

    Component.onCompleted: {
        console.log(child.x, child.width)
        state = "end"
        console.log(child.x, child.width)
        width = 160
        console.log(child.x, child.width)
        state = ""
        console.log(child.x, child.width)
        Qt.quit()
    }
}
