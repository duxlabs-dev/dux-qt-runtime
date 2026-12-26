import QtQuick

Item {
    id: root
    width: 40
    Item { id: child; width: root.width / 2; x: width + 1 }
    states: State {
        name: "big"
        PropertyChanges { child.width: root.width * 2; child.x: 17; root.y: 8 }
        onCompleted: console.log("completed", child.width, child.x, root.y)
    }
    Component.onCompleted: {
        state = "big"
        width = 60
        console.log(child.width, child.x, y)
        state = ""
        console.log(child.width, child.x, y)
        Qt.quit()
    }
}
