import QtQuick
import QtMultimedia
Window {
    visible: true; width:100; height:80
    Video {
        id: movie
        anchors.fill: parent
        fillMode: VideoOutput.PreserveAspectCrop
        loops: MediaPlayer.Infinite
        volume: 0
    }
    Component.onCompleted: {
        movie.source = Qt.resolvedUrl(Qt.platform.os === "osx" ? "fixtures/red.mp4" : "fixtures/red.webm")
        movie.play()
    }
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (!movie.hasVideo || movie.position === 0) return
            console.log(movie.hasVideo,movie.playbackState,movie.loops,movie.volume,movie.error)
            movie.stop()
            console.log(movie.playbackState)
            Qt.quit()
        }
    }
}
