import QtQuick
import QtQuick.Particles
ParticleSystem {
    id: sys
    Emitter { id: e }
    TrailEmitter { id: t }
    ImageParticle { id: p }
    ItemParticle { id: it }
    ParticleGroup { id: gr; name: "test" }
    Component.onCompleted: {
        console.log(running,paused,empty)
        console.log(e.system===sys,e.group,e.shape===null,e.enabled,e.startTime,e.emitRate,e.lifeSpan,e.lifeSpanVariation,e.maximumEmitted,e.size,e.endSize,e.sizeVariation,e.velocity===null,e.acceleration===null,e.velocityFromMovement,Emitter.InfiniteLife)
        console.log(t.system===sys,t.follow,t.emitRate,t.emitRatePerParticle,t.emitShape===null,t.emitHeight,t.emitWidth,TrailEmitter.ParticleSize)
        console.log(p.system===sys,p.groups.length,p.status,p.color,p.colorVariation,p.alpha,p.rotation,p.autoRotation,p.xVector===null,p.yVector===null,p.spritesInterpolate,p.entryEffect)
        console.log(ImageParticle.Null,ImageParticle.Ready,ImageParticle.Loading,ImageParticle.Error,ImageParticle.None,ImageParticle.Fade,ImageParticle.Scale)
        console.log(it.system===sys,it.fade,it.delegate===null)
        console.log(gr.system===sys,gr.name,gr.duration,gr.durationVariation,gr.randomStart)
        Qt.quit()
    }
}
