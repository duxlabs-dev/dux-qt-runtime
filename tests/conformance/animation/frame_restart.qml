import QtQuick

Item {
    FrameAnimation {
        id: f
        running: true
        onTriggered: {
            console.log(currentFrame, elapsedTime > 0, frameTime > 0)
            if (currentFrame === 2) {
                stop()
                console.log("stop", currentFrame, elapsedTime > 0)
                start()
                console.log("start", currentFrame, elapsedTime > 0)
                pause()
                stop()
                console.log("paused", paused, running)
                Qt.quit()
            }
        }
    }
}
