import QtQuick
import QtQuick.Particles

// Changed where the particle's own values aren't exact in single precision.
ParticleSystem {
    Emitter {
        id: source
        enabled: false
        group: "a"
        x: 0.1; y: 0.2; lifeSpan: 60000
        velocity: PointDirection { x: 0.1; y: 0.3 }
        acceleration: PointDirection { x: 0.0001 }
        onEmitParticles: function(particles) {
            particles[0].initialVX = 50
            particles[1].initialVY = -60
            particles[2].initialX = 1000
            particles[3].initialAX = 0
            particles[4].vx = 70
        }
    }
    Affector {
        groups: ["a"]
        once: true
        onAffectParticles: function(particles) {
            for (const p of particles)
                console.log(Math.round(p.x / 100), p.vx.toFixed(1), p.vy.toFixed(1), p.ax.toFixed(4))
            Qt.quit()
        }
    }
    Component.onCompleted: source.burst(6)
}
