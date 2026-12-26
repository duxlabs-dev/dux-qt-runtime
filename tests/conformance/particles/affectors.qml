import QtQuick
import QtQuick.Particles
ParticleSystem {
    id: sys
    Affector { id: custom }
    Gravity { id: g }
    Friction { id: f }
    Wander { id: w }
    Age { id: a }
    Attractor { id: at }
    Turbulence { id: t }
    GroupGoal { id: goal }
    SpriteGoal { id: sg }
    Component.onCompleted: {
        console.log(custom.system===sys, custom.groups.length,custom.whenCollidingWith.length,custom.enabled,custom.once,custom.shape===null,custom.relative,custom.position===null,custom.velocity===null,custom.acceleration===null)
        console.log(g.magnitude,g.acceleration,g.angle,f.factor,f.threshold,w.pace,w.xVariance,w.yVariance,w.affectedParameter)
        g.acceleration=12
        console.log(g.magnitude,g.acceleration,a.lifeLeft,a.advancePosition,at.strength,at.pointX,at.pointY,at.affectedParameter,at.proportionalToDistance)
        console.log(t.strength,goal.goalState,goal.jump,sg.goalState,sg.jump,sg.systemStates)
        console.log(Wander.Position,Wander.Velocity,Wander.Acceleration,Attractor.Position,Attractor.Velocity,Attractor.Acceleration,Attractor.Constant,Attractor.Linear,Attractor.Quadratic,Attractor.InverseLinear,Attractor.InverseQuadratic)
        Qt.quit()
    }
}
