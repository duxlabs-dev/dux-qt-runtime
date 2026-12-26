import QtQuick
AnimatedImage {
    source: "frames/colors.gif"
    loops: 1
    onStatusChanged: if (status === AnimatedImage.Ready)
        console.log("ready", frameCount, currentFrame, sourceSize.width, sourceSize.height, playing)
    onCurrentFrameChanged: console.log("frame", currentFrame, playing)
    onPlayingChanged: console.log("playing", currentFrame, playing)
    onFinished: {
        console.log("finished", currentFrame, playing, paused)
        Qt.callLater(Qt.quit)
    }
}
