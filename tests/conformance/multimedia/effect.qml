import QtQuick
import QtMultimedia
Item {
    SoundEffect { id:s; source: "fixtures/missing.wav"; loops: 2; muted:true }
    Component.onCompleted: console.log(s.status,s.playing,s.loopsRemaining)
    Timer {
        interval: 10; running: true; repeat: true
        onTriggered: {
            if (s.status !== SoundEffect.Error) return
            console.log("loaded",s.status,s.playing,s.loopsRemaining)
            Qt.quit()
        }
    }
}
