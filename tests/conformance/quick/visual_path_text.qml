import QtQuick
import QtQuick.Shapes
Shape {
    id: shape
    ShapePath {
        strokeWidth: -1
        PathText {
            id: label
            x: 30; y: 25
            font.family: "DejaVu Sans"
            font.pixelSize: 40
            text: "0"
        }
    }
    function measure() {
        let r = shape.boundingRect
        console.log(Math.round(label.width), Math.round(label.height), Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height))
    }
    Component.onCompleted: {
        measure()
        label.text = "pg"
        measure()
        label.y = -10
        measure()
        Qt.quit()
    }
}
