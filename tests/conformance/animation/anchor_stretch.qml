import QtQuick

Item {
    width: 100
    Item { id: child; width: 15; anchors.left: parent.left }
    states: State {
        name: "wide"
        AnchorChanges { target: child; anchors.right: child.parent.right }
        PropertyChanges { target: child; anchors.rightMargin: 8 }
    }

    Component.onCompleted: {
        state = "wide"
        console.log(child.x, child.width, child.anchors.rightMargin)
        state = ""
        console.log(child.x, child.width, child.anchors.rightMargin)
        Qt.quit()
    }
}
