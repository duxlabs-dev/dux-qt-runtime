import QtQuick
import QtMultimedia
// What is told when one source follows another, one that isn't there and none, and when it plays again.
Item {
    id: r
    property int step: 0
    readonly property string kind: Qt.platform.os === "osx" ? "mp4" : "webm"
    VideoOutput { id: v }
    MediaPlayer {
        id: p
        videoOutput: v
        onHasVideoChanged: console.log(" hasVideo", hasVideo)
        onPlayingChanged: console.log(" playing", playing)
        onPlaybackStateChanged: console.log(" state", playbackState)
        onMediaStatusChanged: if (mediaStatus !== MediaPlayer.LoadedMedia) console.log(" status", mediaStatus)
        onErrorOccurred: error => console.log(" failed", error, p.error, hasVideo)
        onErrorChanged: console.log(" error", p.error)
    }
    readonly property var steps: [
        ["one", () => { p.source = "fixtures/red." + kind; p.play() }, () => p.mediaStatus === MediaPlayer.EndOfMedia],
        ["again", () => p.play(), () => p.mediaStatus === MediaPlayer.EndOfMedia],
        ["another", () => { p.loops = MediaPlayer.Infinite; p.source = "fixtures/wide." + kind; p.play() }, () => p.mediaStatus === MediaPlayer.BufferedMedia],
        ["pause", () => p.pause(), () => true],
        ["move", () => p.position = 200, () => p.mediaStatus === MediaPlayer.LoadedMedia],
        ["on", () => p.play(), () => p.mediaStatus === MediaPlayer.BufferedMedia],
        ["missing", () => { p.source = "fixtures/missing.webm"; p.play() }, () => p.mediaStatus === MediaPlayer.InvalidMedia],
        ["back", () => { p.source = "fixtures/red." + kind; p.play() }, () => p.mediaStatus === MediaPlayer.BufferedMedia],
        ["none", () => p.source = "", () => p.mediaStatus === MediaPlayer.NoMedia]
    ]
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (r.step && !r.steps[r.step - 1][2]()) return
            if (r.step === r.steps.length) return Qt.quit()
            console.log(r.steps[r.step][0])
            r.steps[r.step++][1]()
        }
    }
}
