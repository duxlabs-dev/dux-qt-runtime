import QtQuick
Window {
    visible: true
    width: 20; height: 20
    Canvas {
        width: 20; height: 20
        property url src: "../quick/visual_image/sample.png"
        onAvailableChanged: if (available) loadImage(src)
        onImageLoaded: requestPaint()
        onPaint: {
            if (!isImageLoaded(src)) return
            let c = getContext("2d")
            c.drawImage(src, 0,0)
            let d = c.getImageData(0,0,1,1).data
            console.log(d[0], d[1], d[2], d[3], isImageLoading(src), isImageError(src))
            unloadImage(src)
            console.log(isImageLoaded(src))
            Qt.callLater(Qt.quit)
        }
    }
}
