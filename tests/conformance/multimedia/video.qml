import QtQuick
import QtMultimedia
Item {
    VideoOutput { id:v; width: 100; height: 80 }
    MediaPlayer { id:p; source:Qt.platform.os === "osx" ? "fixtures/red.mp4" : "fixtures/red.webm"; videoOutput: v }
    Timer {
        interval: 10; running:true; repeat:true
        onTriggered: {
            if (p.mediaStatus !== MediaPlayer.LoadedMedia) return
            console.log(p.mediaStatus,p.duration,p.hasVideo,p.hasAudio,p.videoTracks.length,p.activeVideoTrack)
            console.log(v.sourceRect.width,v.sourceRect.height,v.contentRect.x,v.contentRect.y,v.contentRect.width,v.contentRect.height)
            Qt.quit()
        }
    }
}
