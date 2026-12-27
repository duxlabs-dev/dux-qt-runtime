import QtQuick

Item {
    id: root
    property int n: 10
    width: n
    onWidthChanged: console.log("root", width)
    Rectangle {
        width: { console.log("read width", root.width); return root.width * 2 }
        height: 40
        radius: { console.log("read radius", width); return Math.min(width, height) }
        onWidthChanged: console.log("width", width, radius)
        onRadiusChanged: console.log("radius", radius)
    }
    Component.onCompleted: {
        console.log("ready")
        n = 15
        Qt.quit()
    }
}
