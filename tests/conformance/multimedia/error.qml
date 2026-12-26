import QtQuick
import QtMultimedia
Item {
    MediaPlayer {id:p; onErrorOccurred: (error, message) => console.log("error",error,message.length>0)}
    Component.onCompleted: p.source="fixtures/missing.wav"
    Timer {interval: 10; running: true; repeat: true; onTriggered:{if (p.mediaStatus !== MediaPlayer.InvalidMedia) return;console.log(p.mediaStatus,p.error,p.playbackState);Qt.quit()}}
}
