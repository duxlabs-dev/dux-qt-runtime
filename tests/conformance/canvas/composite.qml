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
            for (const m of ["source-over","source-in","source-out","source-atop","copy","destination-over",
                             "destination-in","destination-out","destination-atop","lighter","xor","qt-clear",
                             "qt-destination","qt-multiply","qt-screen","qt-overlay","qt-darken","qt-difference",
                             "qt-color-burn","qt-color-dodge","qt-exclusion","qt-soft-light","qt-hard-light"]) {
                c.reset()
                c.fillStyle = "red"
                c.fillRect(0,0,10,10)
                c.globalCompositeOperation = m
                c.fillStyle = "blue"
                c.fillRect(5,0,10,10)
                console.log(c.globalCompositeOperation, pixel(1,1), pixel(6,1), pixel(12,1))
            }
            Qt.callLater(Qt.quit)
        }
    }
}
