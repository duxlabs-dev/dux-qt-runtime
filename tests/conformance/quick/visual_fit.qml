import QtQuick

Image {
    asynchronous: true
    width: 65; height: 90
    fillMode: Image.PreserveAspectFit
    source: "visual_image/sample.svg"
    onStatusChanged: if (status === Image.Ready) {
        console.log(paintedWidth,paintedHeight)
        Qt.quit()
    }
}
