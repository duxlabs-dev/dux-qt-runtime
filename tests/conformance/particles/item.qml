import QtQuick
import QtQuick.Particles
ParticleSystem {
    Emitter { id: e; enabled: false }
    ItemParticle {
        id: painter
        delegate: Rectangle {
            width: 10; height: 10
            ItemParticle.onAttached: {
                console.log(ItemParticle.particle===painter)
                Qt.quit()
            }
        }
    }
    Component.onCompleted: e.burst(1)
}
