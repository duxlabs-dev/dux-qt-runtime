import QtQuick
Window {
    visible: true
    width: 20; height: 20
    Canvas {
        width: 20; height: 20
        contextType: "2d"
        onPaint: function(region) {
            let c = context
            function pixel(x, y) {
                let d = c.getImageData(x, y, 1, 1).data
                return [d[0], d[1], d[2], d[3]].join(",")
            }
            c.font = "bold 12px sans-serif"
            console.log(c.measureText("A").width > 0, c.measureText("AA").width > c.measureText("A").width)
            c.textAlign = "center"
            c.textBaseline = "middle"
            c.fillText("H", 10,10)
            let d = c.getImageData(0,0,20,20).data
            let ink = false
            for (let i=3; i<d.length; i+=4) ink = ink || d[i] > 0
            console.log(ink, pixel(0,0))
            Qt.callLater(Qt.quit)
        }
    }
}
