import QtQuick
SpriteSequence {
    running: false
    Sprite { name: "idle"; frameWidth: 3; frameHeight: 4; frameCount: 2; to: ({run:1}) }
    Sprite { name: "run"; frameDuration: 20; frameCount: 3 }
    function show() { console.log(currentSprite, goalSprite, running, sprites.length, implicitWidth, implicitHeight) }
    Component.onCompleted: {
        show()
        jumpTo("run")
        show()
        goalSprite = "idle"
        show()
        running = true
        show()
        console.log(sprites[1].frameCount, sprites[1].frameRate, sprites[1].duration)
        Qt.quit()
    }
}
