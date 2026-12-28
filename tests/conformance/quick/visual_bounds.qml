import QtQuick
import QtQuick.Shapes
Shape {
    ShapePath {
        id: p
        strokeWidth: 4
        startX: 10; startY: 10
        PathLine {x: 90; y: 10}
        PathLine {x: 90; y: 90}
    }
    function dump() {
        console.log(boundingRect.x, boundingRect.y, boundingRect.width, boundingRect.height)
    }
    Component.onCompleted: {
        dump()
        p.capStyle = ShapePath.FlatCap
        dump()
        p.joinStyle = ShapePath.RoundJoin
        dump()
        p.joinStyle = ShapePath.MiterJoin
        dump()
        p.strokeColor = "transparent"
        dump()
        p.strokeWidth = -1
        dump()
        Qt.quit()
    }
}
