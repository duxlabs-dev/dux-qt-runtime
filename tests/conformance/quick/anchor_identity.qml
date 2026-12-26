import QtQuick

Item {
    id: root
    width: 40
    height: 24
    property int padding: 2
    Item {
        id: pane
        anchors.fill: parent
        anchors.margins: root.padding
        onWidthChanged: console.log("width", width)
        Component.onCompleted: console.log("child", width, anchors.margins)
    }
    Component.onCompleted: {
        console.log("root", pane.x, pane.width)
        const a = pane.anchors
        console.log("read", a === pane.anchors, a.fill === root, a.leftMargin)
        padding = 4
        console.log("bound", pane.width, a.leftMargin)
        a.margins = 3
        padding = 1
        console.log("replaced", pane.width, a.leftMargin)
        Qt.quit()
    }
}
