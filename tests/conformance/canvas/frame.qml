import QtQuick
Window {
    visible: true
    width: 20; height: 20
    Canvas {
        width: 20; height: 20
        property int count: 0
        onPaint: function(region) {
            console.log(++count, region.x, region.y, region.width, region.height)
            if (count === 1) {
                let id = requestAnimationFrame(function() { console.log("cancelled") })
                cancelRequestAnimationFrame(id)
                requestAnimationFrame(function(ms) {
                    console.log(typeof ms)
                    markDirty(Qt.rect(2,3,4,5))
                    markDirty(Qt.rect(4,4,6,6))
                })
            } else Qt.callLater(Qt.quit)
        }
    }
}
