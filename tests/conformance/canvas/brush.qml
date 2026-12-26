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
            let g = c.createLinearGradient(4,0,12,0)
            g.addColorStop(1,"blue")
            g.addColorStop(0,"red")
            c.fillStyle = g
            c.fillRect(0,0,20,5)
            console.log(pixel(1,1), pixel(18,1))
            let r = c.createRadialGradient(10,10,0,10,10,5)
            r.addColorStop(0,"yellow")
            r.addColorStop(0.5,"yellow")
            r.addColorStop(1,"green")
            c.fillStyle = r
            c.fillRect(0,5,20,10)
            console.log(pixel(10,10), pixel(1,10))
            c.shadowColor = "blue"
            c.shadowOffsetX = 5
            c.fillStyle = "red"
            c.fillRect(1,16,3,3)
            console.log(pixel(2,17),pixel(7,17))
            Qt.callLater(Qt.quit)
        }
    }
}
