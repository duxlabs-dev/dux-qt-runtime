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
            c.save()
            c.translate(5,5)
            c.beginPath()
            c.arc(5,5,4,0,Math.PI*2)
            c.clip()
            c.fillStyle = "lime"
            c.fillRect(-5,-5,20,20)
            console.log(pixel(10,10), pixel(3,3), pixel(6,6))
            c.restore()
            c.beginPath()
            c.moveTo(1,1)
            c.lineTo(1,6)
            c.lineTo(6,1)
            c.closePath()
            console.log(c.isPointInPath(2,2), c.isPointInPath(5,5))
            c.fillStyle = "blue"
            c.fill()
            console.log(pixel(2,2), pixel(5,5), pixel(10,10))
            c.strokeStyle = "red"
            c.lineWidth = 2
            c.strokeRect(2,2,16,16)
            console.log(pixel(18,10), pixel(15,10))
            c.setLineDash([2,4,6])
            console.log(c.getLineDash().join(","))
            Qt.callLater(Qt.quit)
        }
    }
}
