import QtQuick
import QtMultimedia
Item {
    Component.onCompleted: {
        console.log(MediaPlayer.NoMedia,MediaPlayer.LoadingMedia,MediaPlayer.LoadedMedia,MediaPlayer.StalledMedia,MediaPlayer.BufferingMedia,MediaPlayer.BufferedMedia,MediaPlayer.EndOfMedia,MediaPlayer.InvalidMedia)
        console.log(MediaPlayer.StoppedState,MediaPlayer.PlayingState,MediaPlayer.PausedState,MediaPlayer.Infinite,MediaPlayer.Once)
        console.log(MediaPlayer.NoError,MediaPlayer.ResourceError,MediaPlayer.FormatError,MediaPlayer.NetworkError,MediaPlayer.AccessDeniedError)
        console.log(SoundEffect.Null,SoundEffect.Loading,SoundEffect.Ready,SoundEffect.Error,SoundEffect.Infinite)
        console.log(VideoOutput.Stretch,VideoOutput.PreserveAspectFit,VideoOutput.PreserveAspectCrop,VideoOutput.ClearOutput,VideoOutput.KeepLastFrame)
        Qt.quit()
    }
}
