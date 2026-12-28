import QtQuick
import QtQuick.Shapes
Shape {
    width: 100; height: 100
    ShapePath {
        id: p
        startX: 10; startY: 10
        PathLine { x: 90; y: 10 }
        PathLine { x: 90; y: 90 }
        PathLine { x: 10; y: 10 }
    }
    Component.onCompleted: {
        console.log(p.closed,p.fillRule,p.joinStyle,p.capStyle,p.strokeStyle,p.dashPattern.length,p.trim.start,p.trim.end,p.trim.offset)
        console.log(rendererType, status, fillMode, horizontalAlignment, verticalAlignment)
        console.log(boundingRect.x,boundingRect.y,boundingRect.width,boundingRect.height)
        containsMode = Shape.FillContains
        console.log(contains(Qt.point(60,40)),contains(Qt.point(40,60)))
        Qt.quit()
    }
}
