import QtQuick
AnimatedSprite {
    running: false
    frameCount: 5
    frameWidth: 3
    frameHeight: 4
    function show() { console.log(currentFrame, running, paused, implicitWidth, implicitHeight) }
    Component.onCompleted: {
        show()
        advance()
        show()
        advance(6)
        show()
        advance(-3)
        show()
        start()
        show()
        pause()
        show()
        currentFrame = 2
        resume()
        show()
        stop()
        show()
        restart()
        show()
        Qt.quit()
    }
}
