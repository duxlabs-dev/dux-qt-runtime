import QtQuick
import QtQuick.Shapes

Shape {
    id: shape
    ShapePath {
        id: curve
        startX: 0
        startY: 0
        PathQuad { id: bend; x: 100; y: 0; controlX: 50; controlY: 80 }
    }
    function check() {
        console.log("bounds", boundingRect.width.toFixed(6), boundingRect.height.toFixed(6))
        for (let t of [0.25, 0.5, 0.75]) {
            let p = curve.pointAtPercent(t)
            console.log(t, p.x.toFixed(6), p.y.toFixed(6))
        }
    }
    Component.onCompleted: {
        check()
        bend.controlY = 120
        check()
        curve.scale = Qt.size(2, 2)
        check()
        Qt.quit()
    }
}
