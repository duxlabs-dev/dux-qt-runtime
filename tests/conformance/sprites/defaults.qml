import QtQuick
Item {
    AnimatedImage { id: a }
    AnimatedSprite { id: b }
    SpriteSequence { id: c; Sprite { id: d; name: "idle" } }
    Component.onCompleted: {
        console.log(a.playing, a.paused, a.frameCount, a.currentFrame, a.loops, a.speed, a.finishBehavior, AnimatedImage.Infinite)
        console.log(b.running, b.paused, b.frameCount, b.currentFrame, b.loops, b.reverse, b.interpolate, b.frameSync, b.finishBehavior, AnimatedSprite.Infinite)
        console.log(b.frameWidth, b.frameHeight, b.frameX, b.frameY, b.frameDuration, b.frameRate)
        console.log(c.running, c.interpolate, c.currentSprite, c.goalSprite, c.sprites.length)
        console.log(d.name, d.frames, d.frameCount, d.frameWidth, d.frameHeight, d.frameRate, d.frameDuration, d.duration, d.randomStart)
        Qt.quit()
    }
}
