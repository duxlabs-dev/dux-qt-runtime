import QtQuick
import QtMultimedia
Item {
    MediaPlayer { id: p; source: "fixtures/silence.wav" }
    Component.onCompleted: console.log("start",p.mediaStatus,p.playbackState,p.duration)
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (p.mediaStatus !== MediaPlayer.LoadedMedia) return
            console.log(p.mediaStatus,p.duration,p.hasAudio,p.hasVideo,p.seekable,p.activeAudioTrack,p.activeVideoTrack,p.audioTracks.length,p.bufferProgress)
            p.position=80
            console.log(p.position,p.playbackState)
            Qt.quit()
        }
    }
}
