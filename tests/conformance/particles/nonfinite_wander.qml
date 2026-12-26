import QtQuick
import QtQuick.Particles

ParticleSystem {
    running: true
    Emitter { id: emitter; emitRate: 20; lifeSpan: 1000 }
    Wander { id: wander; xVariance: NaN; pace: 10 }
    Timer { running: true; interval: 200; onTriggered: { console.log(wander.xVariance); Qt.quit() } }
}
