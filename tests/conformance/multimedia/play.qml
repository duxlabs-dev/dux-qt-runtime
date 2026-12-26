import QtQuick
import QtMultimedia
Item {
    MediaPlayer {
        id: p
        source: "fixtures/silence.wav"
        onPlaybackStateChanged: console.log("state",p.playbackState,p.playing)
        onMediaStatusChanged: console.log("status",p.mediaStatus)
    }
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (p.mediaStatus !== MediaPlayer.LoadedMedia) return
            p.play()
            p.pause()
            p.stop()
            console.log(p.playbackState,p.position,p.playing)
            Qt.quit()
        }
    }
}
