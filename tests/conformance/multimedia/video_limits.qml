import QtQuick
import QtMultimedia
Item {
    Video {
        id: v
        volume: 2; loops: 0; playbackRate: -1; position: 500
        onPositionChanged: console.log("position", position === duration ? "duration" : position)
    }
    function told() { return [v.volume, v.loops, v.playbackRate, v.position].join(" ") }
    Component.onCompleted: {
        console.log(told())
        v.loops = 3; v.volume = -1; v.playbackRate = 2; v.position = 7
        console.log(told())
        v.loops = -2; v.volume = 0.5; v.playbackRate = 1
        console.log(told())
        v.loops = -1
        v.muted = true // Seeking must work without a sound server.
        v.source = Qt.resolvedUrl(Qt.platform.os === "osx" ? "fixtures/red.mp4" : "fixtures/red.webm")
        v.position = 300
        console.log(told())
    }
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (!v.seekable) return
            v.position = 99999
            console.log(v.position === v.duration, v.loops, v.playbackRate)
            v.position = -5
            console.log(told())
            Qt.quit()
        }
    }
}
