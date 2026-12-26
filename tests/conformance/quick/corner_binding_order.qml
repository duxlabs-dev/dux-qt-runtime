import QtQuick

Rectangle {
    id: root
    property int base: 6
    radius: base * 2
    onRadiusChanged: console.log("radius", radius)
    onTopLeftRadiusChanged: console.log("corner", topLeftRadius)
    Item {
        id: layer
        property real corner: {
            console.log("read", parent.topLeftRadius)
            return parent.topLeftRadius
        }
        onCornerChanged: console.log("layer", corner)
        Component.onCompleted: console.log("child", corner)
    }
    Component.onCompleted: {
        console.log("root", layer.corner)
        base++
        console.log("end", layer.corner)
        Qt.quit()
    }
}
