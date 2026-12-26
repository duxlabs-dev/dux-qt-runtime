import QtQuick

Item {
    id: root
    width: 120; height: 90
    property bool ready: false
    Item {
        id: box
        anchors.fill: parent
        anchors.leftMargin: 3
        function trace(field) {
            if (root.ready) console.log(field, x, y, width, height, anchors.topMargin, anchors.rightMargin, anchors.bottomMargin)
        }
        onXChanged: trace("x")
        onYChanged: trace("y")
        onWidthChanged: trace("width")
        onHeightChanged: trace("height")
    }
    Component.onCompleted: {
        ready = true
        box.anchors.margins = 5
        box.trace("done")
        Qt.quit()
    }
}
