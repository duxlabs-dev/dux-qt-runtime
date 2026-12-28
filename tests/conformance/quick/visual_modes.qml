import QtQuick

Item {
    property int count: 0
    function loaded() {
        if (++count < 7) return
        for (let i=0; i < 7; ++i) {
            let img = children[i]
            console.log(img.fillMode, img.paintedWidth, img.paintedHeight, img.implicitWidth, img.implicitHeight)
        }
        Qt.quit()
    }
    Image { width: 30; height: 24; asynchronous: true; source: "visual_image/sample.png"; fillMode: Image.Stretch; onStatusChanged: if (status === Image.Ready) parent.loaded() }
    Image { width: 30; height: 24; asynchronous: true; source: "visual_image/sample.png"; fillMode: Image.PreserveAspectFit; onStatusChanged: if (status === Image.Ready) parent.loaded() }
    Image { width: 30; height: 24; asynchronous: true; source: "visual_image/sample.png"; fillMode: Image.PreserveAspectCrop; onStatusChanged: if (status === Image.Ready) parent.loaded() }
    Image { width: 30; height: 24; asynchronous: true; source: "visual_image/sample.png"; fillMode: Image.Tile; onStatusChanged: if (status === Image.Ready) parent.loaded() }
    Image { width: 30; height: 24; asynchronous: true; source: "visual_image/sample.png"; fillMode: Image.TileVertically; onStatusChanged: if (status === Image.Ready) parent.loaded() }
    Image { width: 30; height: 24; asynchronous: true; source: "visual_image/sample.png"; fillMode: Image.TileHorizontally; onStatusChanged: if (status === Image.Ready) parent.loaded() }
    Image { width: 30; height: 24; asynchronous: true; source: "visual_image/sample.png"; fillMode: Image.Pad; onStatusChanged: if (status === Image.Ready) parent.loaded() }
}
