import QtQuick
import QtMultimedia
Window {
    visible: true; width: 100; height: 80
    VideoOutput { id:v; anchors.fill: parent }
    MediaPlayer { id:p; source:Qt.platform.os === "osx" ? "fixtures/red.mp4" : "fixtures/red.webm"; videoOutput:v; autoPlay:true; loops:MediaPlayer.Infinite }
    Timer {
        interval: 10; running:true; repeat:true
        // The rectangle follows the picture and the fill mode a frame later.
        property rect shown: Qt.rect(0, 0, 100, 80)
        onTriggered: {
            if (!v.sourceRect.width || v.contentRect === shown) return
            shown = v.contentRect
            if(v.fillMode === 1) console.log(p.playbackState,p.hasVideo,v.sourceRect.width,v.sourceRect.height)
            console.log(v.contentRect.x,v.contentRect.y,v.contentRect.width,v.contentRect.height)
            if (v.fillMode === 1) v.fillMode = 2
            else if (v.fillMode === 2) v.fillMode = 0
            else { p.stop(); Qt.quit() }
        }
    }
}
