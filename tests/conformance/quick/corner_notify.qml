import QtQuick

Rectangle {
    id: rect
    onRadiusChanged: console.log("radius", radius, topLeftRadius, antialiasing)
    onTopLeftRadiusChanged: console.log("tl", topLeftRadius, topRightRadius)
    onTopRightRadiusChanged: console.log("tr", topRightRadius)
    onBottomLeftRadiusChanged: console.log("bl", bottomLeftRadius)
    onBottomRightRadiusChanged: console.log("br", bottomRightRadius)
    onAntialiasingChanged: console.log("aa", antialiasing)
    Component.onCompleted: {
        radius = 10
        topRightRadius = 9
        radius = 0
        topRightRadius = undefined
        Qt.quit()
    }
}
