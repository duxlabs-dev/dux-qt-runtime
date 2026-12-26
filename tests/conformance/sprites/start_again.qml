import QtQuick

AnimatedSprite {
    running: false
    source: "frames/colors.png"
    frameCount: 3
    frameWidth: 2
    frameHeight: 4
    frameDuration: 100000

    function show(text) { console.log(text, currentFrame, running, paused) }

    Component.onCompleted: {
        start()
        currentFrame = 2
        show("running")
        start()
        show("start")
        pause()
        start()
        show("start paused")
        currentFrame = 2
        restart()
        show("restart paused")
        stop()
        currentFrame = 1
        show("stopped")
        start()
        show("start stopped and paused")
        resume()
        currentFrame = 2
        restart()
        show("restart")
        Qt.quit()
    }
}
