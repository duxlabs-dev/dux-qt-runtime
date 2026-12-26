import QtQuick

Item {
    width: 200; height: 80
    Item {
        id: panel
        anchors.fill: parent
        anchors.margins: 10
        onWidthChanged: console.log("panel width", width, child.width, child.height)
        onHeightChanged: console.log("panel height", height, child.width, child.height)
        Item {
            id: child
            anchors.fill: parent
            onWidthChanged: console.log("child width", width, height)
            onHeightChanged: console.log("child height", width, height)
        }
    }
    Component.onCompleted: {
        console.log("done", child.width, child.height)
        Qt.quit()
    }
}
