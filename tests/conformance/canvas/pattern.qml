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
            let d = c.createImageData(2,1)
            d.data[0] = 255
            d.data[3] = 255
            d.data[6] = 255
            d.data[7] = 255
            c.fillStyle = c.createPattern(d,"repeat")
            c.fillRect(1,1,6,2)
            console.log(pixel(1,1), pixel(2,1), pixel(3,2))
            c.beginPath()
            c.rect(1,4,8,2)
            c.fill()
            console.log(pixel(1,4), pixel(2,4), pixel(10,4))
            c.drawImage(d,1,10)
            console.log(pixel(1,10), pixel(2,10))
            console.log(c.createImageData(d).data[3])
            Qt.callLater(Qt.quit)
        }
    }
}
