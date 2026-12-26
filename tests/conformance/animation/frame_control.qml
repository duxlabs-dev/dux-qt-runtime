import QtQuick

Item {
    FrameAnimation {
        id: frame
        onTriggered: {
            console.log(currentFrame, frameTime >= 0, elapsedTime >= frameTime, smoothFrameTime >= 0)
            if (currentFrame === 2) {
                pause()
                console.log(paused, running)
                resume()
                stop()
                console.log(paused, running, currentFrame)
                reset()
                console.log(currentFrame, elapsedTime)
                Qt.quit()
            }
        }
    }
    Component.onCompleted: {
        console.log(frame.currentFrame, frame.elapsedTime)
        frame.start()
        console.log(frame.running, frame.currentFrame)
    }
}
