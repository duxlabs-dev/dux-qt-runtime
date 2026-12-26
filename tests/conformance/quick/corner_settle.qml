import QtQuick

Rectangle {
    id: rect
    property int base: 6
    topLeftRadius: { console.log("explicit", base); return base }
    radius: { console.log("all", base); return base * 2 }
    onRadiusChanged: console.log("radius", radius)
    onTopLeftRadiusChanged: console.log("tl", topLeftRadius)
    onTopRightRadiusChanged: console.log("tr", topRightRadius)
    Component.onCompleted: {
        console.log("done", topLeftRadius, topRightRadius)
        Qt.quit()
    }
}
