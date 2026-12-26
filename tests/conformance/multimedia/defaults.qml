import QtQuick
import QtMultimedia
Item {
    MediaPlayer { id: p }
    AudioOutput { id: a }
    SoundEffect { id: s }
    VideoOutput { id: v; width:100; height:50 }
    Video {id: movie}
    MediaDevices { id: devices }
    Component.onCompleted: {
        console.log(p.duration,p.position,p.bufferProgress,p.hasAudio,p.hasVideo,p.seekable,p.playing,p.playbackRate,p.loops,p.playbackState,p.mediaStatus,p.error,p.autoPlay)
        console.log(p.activeAudioTrack,p.activeVideoTrack,p.activeSubtitleTrack,p.audioTracks.length,p.videoTracks.length,p.subtitleTracks.length,p.metaData.isEmpty())
        console.log(p.pitchCompensationAvailability,p.pitchCompensation)
        console.log(a.volume,a.muted)
        console.log(s.status,s.playing,s.loops,s.loopsRemaining,s.volume,s.muted,SoundEffect.Infinite,MediaPlayer.Infinite)
        console.log(v.fillMode,v.endOfStreamPolicy,v.orientation,v.mirrored,v.contentRect.x,v.contentRect.width,v.contentRect.height,v.sourceRect.width)
        console.log(movie.fillMode,movie.playbackState,movie.hasVideo,movie.volume,movie.muted,movie.loops,movie.autoPlay)
        Qt.quit()
    }
}
