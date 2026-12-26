import QtQuick

Item {
    id: root
    width: 100
    height: 50
    Rectangle {
        anchors.fill: parent
        anchors.margins: -2
        radius: {
            console.log("read", width, height)
            return Math.min(width, height) / 2
        }
        onWidthChanged: console.log("width", width, height, radius)
        onHeightChanged: console.log("height", width, height, radius)
        Component.onCompleted: console.log("child", width, height, radius)
    }
    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
