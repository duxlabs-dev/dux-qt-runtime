import QtQuick
import QtQuick.Particles
ParticleSystem {
    Emitter { id: e; enabled: false; group:"parent"; size:20 }
    TrailEmitter {
        follow:"parent"
        group:"child"
        emitRatePerParticle:20
        onEmitFollowParticles: function(a,p) {
            console.log(a.length>0, p.startSize, a[0].initialX, a[0].initialY)
            Qt.quit()
        }
    }
    Component.onCompleted: e.burst(1,8,13)
}
