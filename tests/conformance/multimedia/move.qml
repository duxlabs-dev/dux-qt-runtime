import QtQuick
import QtMultimedia
Item {
    VideoOutput { id:a; width: 100; height: 80 }
    VideoOutput { id:b; width: 100; height: 80 }
    MediaPlayer { id:p; source:Qt.platform.os === "osx" ? "fixtures/red.mp4" : "fixtures/red.webm"; videoOutput: a; loops: MediaPlayer.Infinite }
    // An output keeps its last picture when the player goes on to another, until it is cleared itself.
    Timer {
        interval: 10; running:true; repeat:true
        property int step: 0
        property var steps: [
            { ready: () => p.mediaStatus === MediaPlayer.LoadedMedia, then: () => p.play() },
            { ready: () => a.sourceRect.width > 0, then: () => p.videoOutput = b },
            { ready: () => b.sourceRect.width > 0 && p.position > 0, then: () => p.pause() },
            { ready: () => p.playbackState === MediaPlayer.PausedState, then: () => { a.clearOutput(); p.videoOutput = a } },
            { ready: () => a.sourceRect.width > 0, then: () => p.videoOutput = null },
            { ready: () => p.playbackState === MediaPlayer.PausedState, then: () => p.stop() },
            { ready: () => p.playbackState === MediaPlayer.StoppedState, then: () => { p.videoOutput = b; p.play() } },
            { ready: () => p.position > 0 && b.sourceRect.width > 0, then: () => p.stop() },
            { ready: () => b.sourceRect.width === 0, then: () => Qt.quit() },
        ]
        onTriggered: {
            const at = steps[step]
            if (!at.ready()) return
            console.log(step,p.playbackState,a.sourceRect.width,b.sourceRect.width)
            at.then()
            step++
        }
    }
}
