import QtQuick
import QtMultimedia
Item {
    MediaPlayer {
        id:p
        source: "fixtures/silence.wav"
        autoPlay: true
        onPlaybackStateChanged: console.log("state",p.playbackState,p.playing)
        onMediaStatusChanged: {
            console.log("status",p.mediaStatus)
            if (p.mediaStatus !== MediaPlayer.BufferingMedia) return
            console.log(p.playbackState,p.playing)
            Qt.quit()
        }
    }
}
