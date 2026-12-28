import QtQuick

Rectangle {
    id: r
    Gradient {
        id: g
        GradientStop {}
        GradientStop { position: 1; color: "red" }
    }
    function dump() {
        console.log(color, radius, topLeftRadius, topRightRadius, bottomLeftRadius, bottomRightRadius, antialiasing)
    }
    Component.onCompleted: {
        dump()
        console.log(border.color, border.width, border.pixelAligned, gradient, g.orientation, Gradient.Horizontal, Gradient.Vertical, g.stops[0].color)
        topLeftRadius = 4
        dump()
        radius = 3
        dump()
        radius = 0
        dump()
        topLeftRadius = undefined
        dump()
        gradient = g
        console.log(gradient.stops.length)
        Qt.quit()
    }
}
