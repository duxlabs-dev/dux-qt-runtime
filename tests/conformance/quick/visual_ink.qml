import QtQuick
import QtQuick.Shapes
Item {
    FontMetrics { id: metrics; font: label.font }
    TextMetrics { id: ink; font: label.font; text: label.text }
    Shape {
        id: shape
        ShapePath {
            strokeWidth: -1
            PathText {
                id: label
                x: 30; y: 25
                font.family: "Google Sans Flex"
                font.pixelSize: 64
                font.hintingPreference: Font.PreferNoHinting
            }
        }
    }
    function box(r) { return [r.x, r.y, r.width, r.height].map(n => Math.round(n * 10) / 10).join(" ") }
    Component.onCompleted: {
        for (let t of ["0", "1", "4", "j", "0123456789", "Hello"]) {
            label.text = t
            console.log(t, box(ink.tightBoundingRect), box(metrics.tightBoundingRect(t)))
            console.log(Math.round(label.width), Math.round(label.height), box(shape.boundingRect))
        }
        Qt.quit()
    }
}
