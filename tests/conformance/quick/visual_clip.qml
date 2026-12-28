import QtQuick
Image {
    asynchronous: true
    source: "visual_image/sample.png"
    sourceSize: Qt.size(20, 10)
    sourceClipRect: Qt.rect(5, 0, 10, 8)
    onStatusChanged: if (status === Image.Ready) {
        console.log(implicitWidth, implicitHeight, sourceSize.width, sourceSize.height, paintedWidth, paintedHeight)
        Qt.quit()
    }
}
