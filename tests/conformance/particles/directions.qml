import QtQuick
import QtQuick.Particles
ParticleSystem {
    Emitter {
        id: source
        enabled: false
        velocity: CumulativeDirection {
            PointDirection { x: 8; y: -3 }
            AngleDirection { angle: 90; magnitude: 23 }
        }
        acceleration: TargetDirection { targetX: 6; targetY: 8; magnitude: 3; proportionalMagnitude: true }
        onEmitParticles: function(particles) {
            let p = particles[0]
            console.log(p.initialVX,p.initialVY,p.initialAX,p.initialAY)
            Qt.quit()
        }
    }
    PointDirection { id: pointDir }
    AngleDirection { id: angleDir }
    TargetDirection { id: targetDir }
    RectangleShape { id: rect }
    EllipseShape { id: ellipse }
    LineShape { id: line }
    Component.onCompleted: {
        console.log(pointDir.x,pointDir.y,pointDir.xVariation,pointDir.yVariation,angleDir.angle,angleDir.magnitude,angleDir.angleVariation,angleDir.magnitudeVariation)
        console.log(targetDir.targetX,targetDir.targetY,targetDir.targetVariation,targetDir.proportionalMagnitude,targetDir.magnitude,targetDir.magnitudeVariation,rect.fill,ellipse.fill,line.mirrored)
        source.burst(1)
    }
}
