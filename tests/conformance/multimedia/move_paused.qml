import QtQuick
import QtMultimedia
Item {
    VideoOutput { id:a; width: 100; height: 80 }
    VideoOutput { id:b; width: 100; height: 80 }
    MediaPlayer { id:p; source:Qt.platform.os === "osx" ? "fixtures/red.mp4" : "fixtures/red.webm"; videoOutput: a; loops: MediaPlayer.Infinite }
    // However often a paused player gets an output, it shows its picture there.
    Timer {
        interval: 10; running:true; repeat:true
        property int step: 0
        property var steps: [
            { ready: () => p.mediaStatus === MediaPlayer.LoadedMedia, then: () => p.play() },
            { ready: () => a.sourceRect.width > 0, then: () => p.pause() },
            { ready: () => p.playbackState === MediaPlayer.PausedState, then: () => p.videoOutput = null },
            { ready: () => p.videoOutput === null, then: () => { a.clearOutput(); p.videoOutput = a } },
            { ready: () => a.sourceRect.width > 0, then: () => p.videoOutput = b },
            { ready: () => b.sourceRect.width > 0, then: () => { b.clearOutput(); p.videoOutput = null; p.videoOutput = b } },
            { ready: () => b.sourceRect.width > 0, then: () => { a.clearOutput(); p.videoOutput = a } },
            { ready: () => a.sourceRect.width > 0, then: () => Qt.quit() },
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
