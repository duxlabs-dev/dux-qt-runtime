import QtQuick
Window {
    visible: true
    width: 40; height: 30
    Canvas {
        width: 40; height: 30
        contextType: "2d"
        onPaint: {
            let c = context
            let read = (x, y) => Array.from(c.getImageData(x, y, 1, 1).data).join(",")
            c.fillStyle = "blue"
            c.fillRect(0, 0, 40, 30)
            c.fillStyle = "red"
            c.fillRect(20, 20, -10, -10)
            console.log(read(15, 15), read(5, 5), read(21, 15))
            c.clearRect(10, 10, -8, -8)
            console.log(read(5, 5), read(30, 5))
            c.fillStyle = "lime"
            c.fillRect(40, 30, -40, -30)
            console.log(read(15, 15), read(39, 29))
            c.clearRect(40, 30, -40, -30)
            console.log(read(15, 15))
            // One that isn't a rectangle changes nothing.
            c.fillRect(0, 0, 40, 30)
            c.clearRect(NaN, 0, 40, 30)
            console.log(read(15, 15))
            Qt.callLater(Qt.quit)
        }
    }
}
