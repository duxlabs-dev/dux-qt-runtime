import QtQuick

Item {
    property bool second: false
    FrameAnimation {
        id: f
        running: true
        onTriggered: {
            if (second) { console.log("again", currentFrame); Qt.quit() }
            else if (currentFrame === 2) {
                second = true
                restart()
                console.log(currentFrame, elapsedTime === 0, frameTime === 0, smoothFrameTime === 0)
            }
        }
    }
}
