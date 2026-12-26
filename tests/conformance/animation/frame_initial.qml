import QtQuick

Item {
    property int triggers: 0
    FrameAnimation {
        id: f
        running: true
        onTriggered: {
            console.log("frame", currentFrame, elapsedTime === 0)
            triggers++
            if (triggers === 2) {
                reset()
                console.log("reset", currentFrame, elapsedTime === 0, frameTime === 0, smoothFrameTime === 0)
            }
            if (triggers === 4) Qt.quit()
        }
    }
    Component.onCompleted: console.log("initial", f.currentFrame)
}
