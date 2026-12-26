import QtQuick
import QtMultimedia
Item {
    VideoOutput { id:v; width: 100; height: 80 }
    MediaPlayer { id:p; source:Qt.platform.os === "osx" ? "fixtures/red.mp4" : "fixtures/red.webm"; videoOutput: v }
    // A picture comes without playing: the first one, and the one of a seek.
    Timer {
        interval: 10; running:true; repeat:true
        property int step: 0
        property var steps: [
            { ready: () => p.mediaStatus === MediaPlayer.LoadedMedia, then: () => p.pause() },
            { ready: () => v.sourceRect.width > 0, then: () => v.clearOutput() },
            { ready: () => v.sourceRect.width === 0, then: () => p.position = 200 },
            { ready: () => v.sourceRect.width > 0, then: () => { p.stop(); Qt.quit() } },
        ]
        onTriggered: {
            const at = steps[step]
            if (!at.ready()) return
            console.log(step,p.playbackState,v.sourceRect.width,v.sourceRect.height)
            at.then()
            step++
        }
    }
}
