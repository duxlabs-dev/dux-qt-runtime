import QtQuick

Image {
    width: 30
    height: 24
    asynchronous: true
    sourceSize.width: 16
    source: "visual_image/sample.svg"
    fillMode: Image.PreserveAspectFit
    onStatusChanged: if (status === Image.Ready) {
        console.log(implicitWidth, implicitHeight, sourceSize.width, sourceSize.height, progress, frameCount)
        console.log(paintedWidth, paintedHeight, horizontalAlignment, verticalAlignment)
        Qt.quit()
    }
}
