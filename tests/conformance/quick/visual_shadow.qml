import QtQuick
import QtQuick.Effects

RectangularShadow {
    id: sh
    width: 100; height: 60
    offset: Qt.vector2d(3, 4)
    blur: 12; radius: 6; spread: 3
    color: "red"
    material: Rectangle {
        id: mat
        property real blur: -1
        property vector4d cornerRadius
        property vector2d rectSize
        property vector2d iResolution
    }
    function show() {
        console.log(blur, radius, topLeftRadius, topRightRadius, spread, mat.parent === sh)
        console.log(mat.x,mat.y,mat.width,mat.height,mat.color,mat.blur,mat.cornerRadius,mat.rectSize,mat.iResolution)
    }
    Component.onCompleted: {
        show()
        topLeftRadius = 13
        radius = -1
        blur = -2
        spread = -6
        show()
        topLeftRadius = undefined
        radius = 120
        blur = 4
        show()
        Qt.quit()
    }
}
