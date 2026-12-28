import QtQuick

BorderImage {
    width: 124; height: 72
    asynchronous: true
    source: "visual_image/panel.sci"
    onStatusChanged: if (status === BorderImage.Ready) {
        console.log(sourceSize.width, sourceSize.height, implicitWidth, implicitHeight, progress)
        console.log(border.left, border.top, border.right, border.bottom)
        console.log(horizontalTileMode, verticalTileMode, currentFrame, frameCount, mirror, mirrorVertically)
        Qt.quit()
    }
}
