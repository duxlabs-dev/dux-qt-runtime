import QtQuick
AnimatedImage {
    source: "frames/colors.gif"
    playing: false
    onStatusChanged: if (status === AnimatedImage.Ready) {
        console.log(currentFrame, frameCount, playing, paused)
        currentFrame = 2
        console.log(currentFrame)
        playing = true
        console.log(currentFrame, playing)
        paused = true
        console.log(currentFrame, playing, paused)
        playing = false
        console.log(currentFrame, playing, paused)
        Qt.quit()
    }
}
