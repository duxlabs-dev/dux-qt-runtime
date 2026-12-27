import QtQuick
import QtMultimedia

Window {
    width: 1920
    height: 1080
    visible: true
    visibility: Window.FullScreen
    color: "black"
    Video {
        anchors.fill: parent
        source: Qt.application.arguments[Qt.application.arguments.length - 1]
        loops: MediaPlayer.Infinite
        muted: true
        autoPlay: true
        onErrorOccurred: (error, text) => console.warn("FAILED", text)
    }
}
