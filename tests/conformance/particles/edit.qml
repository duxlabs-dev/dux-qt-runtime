import QtQuick
import QtQuick.Particles
ParticleSystem {
    Emitter {
        id: e
        enabled: false
        group: "a"
        onEmitParticles: function(a) {
            a[0].vx = 48
            a[1].discard()
        }
    }
    Affector {
        groups: ["a"]
        once: true
        onAffectParticles: function(a,dt) {
            console.log(a.length,a[0].vx,a[0].startSize,dt)
            Qt.quit()
        }
    }
    Component.onCompleted: e.burst(2)
}
