import QtQuick
import QtQuick.Particles
ParticleSystem {
    width: 100; height: 100
    Emitter {
        id: source
        enabled: false
        x: 10; y: 20; size: 12; lifeSpan: 3000
        velocity: PointDirection { x: 15; y: -3 }
        acceleration: PointDirection { y: 4 }
        onEmitParticles: function(particles) {
            let p = particles[0]
            console.log(particles.length,p.initialX,p.initialY,p.initialVX,p.initialVY,p.initialAX,p.initialAY)
            console.log(p.lifeSpan,p.startSize,p.endSize,p.rotation,p.rotationVelocity,p.autoRotate,p.update)
            console.log(p.red,p.green,p.blue,p.alpha)
            Qt.quit()
        }
    }
    Component.onCompleted: source.burst(4,3,7)
}
