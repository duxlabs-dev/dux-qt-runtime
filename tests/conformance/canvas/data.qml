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
            console.log(d.width, d.height, d.data.length, d.data[0], Array.isArray(d.data))
            d.data[0] = 255
            d.data[1] = 100
            d.data[2] = 30
            d.data[3] = 128
            d.data[6] = 255
            d.data[7] = 255
            c.putImageData(d, 1,1, 0,0,2,1)
            console.log(pixel(1,1), pixel(2,1))
            let copy = c.getImageData(1,1,2,1)
            copy.data[2] = 200
            c.putImageData(copy, 4,4, 0,0,1,1)
            console.log(pixel(1,1), pixel(4,4), pixel(5,4))
            let row = c.createImageData(4,1)
            for (let i=0; i<4; i++) {
                row.data[i*4] = 40*(i+1)
                row.data[i*4+3] = 255
            }
            console.log(c.putImageData(row,10,1),pixel(10,1))
            c.putImageData(row,10,2,1,0,3,1)
            console.log(pixel(10,2),pixel(11,2),pixel(12,2))
            c.translate(2,3)
            c.putImageData(d, 5,6, 0,0,2,1)
            console.log(pixel(5,6), pixel(7,9), pixel(8,9))
            Qt.callLater(Qt.quit)
        }
    }
}
