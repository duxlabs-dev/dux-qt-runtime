import QtQuick
import QtQuick.Particles
ParticleSystem {
    Emitter {
        id: source
        width: 100; height: 100; enabled: false; maximumEmitted: 5000
        shape: EllipseShape {}
        size: 12; sizeVariation: 4; lifeSpan: 3000; lifeSpanVariation: 500
        velocity: PointDirection { x: 10; xVariation: 4 }
        onEmitParticles: function(a) {
            let n=a.length,s=0,s2=0,v=0,t=0,w=0,k=0
            for(let p of a) {
                let x=(p.initialX-50)/50, y=(p.initialY-50)/50
                s+=x;s2+=x*x+y*y
                v+=(p.initialVX-10)**2
                t+=(p.lifeSpan-3)**2
                w+=(p.startSize-12)**2
                k+=p.startSize===p.endSize
            }
            // Uniform radius gives E[r²]=1/3. Uniform ±d gives variance d²/3.
            console.log(n,k,Math.abs(s/n)<0.04,Math.abs(s2/n-1/3)<0.03)
            console.log(Math.abs(v/n-16/3)<0.4,Math.abs(t/n-1/12)<0.008,Math.abs(w/n-16/3)<0.4)
            Qt.quit()
        }
    }
    Component.onCompleted: source.burst(4000)
}
