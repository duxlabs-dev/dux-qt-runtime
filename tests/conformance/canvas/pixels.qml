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
            console.log(available, region.x, region.y, region.width, region.height)
            console.log(canvasSize.width, tileSize.height, canvasWindow.width, renderStrategy, renderTarget)
            console.log(getContext("2d") === c, c.fillRect(0,0,1,1) === c)
            console.log(pixel(0,0), pixel(19,19))
            c.fillStyle = "rgba(255,0,0,0.5)"
            c.fillRect(2,2,4,4)
            console.log(pixel(2,2), pixel(6,6))
            c.globalAlpha = 0.5
            c.fillStyle = "blue"
            c.fillRect(8,8,2,2)
            console.log(pixel(8,8))
            c.clearRect(2,2,1,1)
            console.log(pixel(2,2), pixel(3,3))
            console.log(toDataURL().slice(0,30))
            Qt.callLater(Qt.quit)
        }
    }
}
