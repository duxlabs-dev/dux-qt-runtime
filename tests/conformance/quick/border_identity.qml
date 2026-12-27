import QtQuick

Rectangle {
    id: root
    width: 30
    height: 20
    property real v: 2
    border.width: v
    border.color: "red"
    onVChanged: console.log("v", v)
    Component.onCompleted: {
        const pen = border
        console.log("before", pen === border, pen.width, pen.color)
        pen.widthChanged.connect(function() { console.log("width", pen.width) })
        v = 4
        pen.width = 3
        v = 6
        console.log("after", border.width)
        Qt.quit()
    }
}
