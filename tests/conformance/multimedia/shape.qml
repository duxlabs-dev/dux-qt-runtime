import QtQuick
import QtMultimedia
// Its pixels are wider than high, 16 to 11.
Item {
    VideoOutput { id: v; width: 100; height: 80 }
    MediaPlayer { id: p; source: Qt.platform.os === "osx" ? "fixtures/wide.mp4" : "fixtures/wide.webm"; videoOutput: v; autoPlay: true; loops: MediaPlayer.Infinite }
    Timer {
        property int step: 0
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (!v.sourceRect.width) return
            const r = v.contentRect
            console.log(v.sourceRect.width, v.sourceRect.height, v.implicitWidth, v.implicitHeight, r.x, r.y.toFixed(3), r.width, r.height.toFixed(3))
            if (step++) { p.stop(); Qt.quit() }
            v.orientation = 90
        }
    }
}
