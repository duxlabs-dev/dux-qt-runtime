import QtQuick
import QtMultimedia
Item {
    AudioOutput { id: a }
    SoundEffect { id: s }
    MediaPlayer { id: p; audioOutput: a }
    VideoOutput { id: v; width: 64; height: 40 }
    Component.onCompleted: {
        for(let x of [-1,0,2,0.5]) {
            s.loops=x; p.loops=x
            a.volume=x; s.volume=x; p.playbackRate=x
            console.log("set",x,s.loops,p.loops,a.volume,s.volume,p.playbackRate)
        }
        p.play(); p.pause(); p.position=40
        console.log(p.playbackState,p.mediaStatus,p.position,p.playing)
        for(let x of [90,-90,45,450,0]) {
            v.orientation=x
            console.log("rotation",v.orientation,v.contentRect.width,v.contentRect.height)
        }
        Qt.quit()
    }
}
