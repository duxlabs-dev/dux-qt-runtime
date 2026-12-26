import QtQuick
import QtQuick.Particles
ParticleSystem {
    running: false
    onRunningChanged: console.log("running",running)
    onPausedChanged: console.log("paused",paused)
    function show() {console.log(running,paused,empty)}
    Component.onCompleted: {
        show()
        pause()
        show()
        start()
        show()
        pause()
        stop()
        show()
        restart()
        show()
        pause()
        reset()
        show()
        resume()
        show()
        Qt.quit()
    }
}
