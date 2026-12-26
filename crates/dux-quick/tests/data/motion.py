from pathlib import Path
from PySide6.QtCore import QVariantAnimation
from qt import app, make

def sample(anim, start, end, props):
    obj = make(f'''Item {{
        x: {start}
        {anim}Animation on x {{ to: {end}; {props} }}
    }}''')
    clock = QVariantAnimation()
    clock.setStartValue(0.)
    clock.setEndValue(1.)
    clock.setDuration(1000)
    clock.start()
    last = 0
    while last < 160:
        app.processEvents()
        if clock.currentTime() != last:
            last = clock.currentTime()
            yield last, obj.property("x")
    clock.stop()

with Path(__file__).with_suffix(".txt").open("w") as out:
    for k,d,m,mod,v,start,end in [
        (3,.6,1,0,0,0,16),(2,.3,2,0,0,5,80),(2,.3,1,360,0,350,10),
        (3,.1,1,0,25,0,10),(0,0,1,0,80,0,30),(2,.3,1,360,0,10,350)]:
        props=f"spring: {k}; damping: {d}; mass: {m}; modulus: {mod}; velocity: {v}"
        print("spring", k,d,m,mod,v,start,end,*[f"{t}:{x}" for t,x in sample("Spring",start,end,props)],file=out)
    for v,d,e in [(100,-1,40),(200,-1,-1),(-1,400,-1),(100,120,0),(90,500,30)]:
        props=f"velocity: {v}; duration: {d}; maximumEasingTime: {e}"
        print("smooth",v,d,e,*[f"{t}:{x}" for t,x in sample("Smoothed",0,40,props)],file=out)
    for mode in ["Numerical","Shortest","Clockwise","Counterclockwise"]:
        for a,b in [(350,10),(10,350),(30,220),(0,-180)]:
            obj=make(f'''Item {{
                id: box
                property real t: 0
                AnimationController {{
                    progress: box.t
                    animation: RotationAnimation {{target: box; property: "rotation"; from: {a}; to: {b}; duration: 1000; direction: RotationAnimation.{mode} }}
                }}
            }}''')
            for t in [.25,.5,.75,1.]:
                obj.setProperty("t",t)
                print("rotation",mode,a,b,t,obj.property("rotation"),file=out)
    for mode in ["Eased", "Immediate", "Sync"]:
        obj = make(f'''Item {{
            property real dest: 0
            x: dest
            Behavior on x {{SmoothedAnimation {{ velocity: 100; reversingMode: SmoothedAnimation.{mode} }} }}
        }}''')
        obj.setProperty("dest",40.)
        clock = QVariantAnimation()
        clock.setDuration(1000)
        clock.start()
        last = 0
        seq=[]
        while last < 224:
            app.processEvents()
            if clock.currentTime() != last:
                last = clock.currentTime()
                if len(seq)==5:
                    obj.setProperty("dest",-20.)
                seq.append(f"{last}:{obj.property('x')}")
        print("reverse",mode,*seq,file=out)
        clock.stop()
    obj=make('''Item {
        id: box
        property real t: 0
        property color tint: "red"
        property rect area: Qt.rect(0,0,0,0)
        property vector3d v: Qt.vector3d(0,0,0)
        AnimationController {
            progress: box.t
            animation: ParallelAnimation {
                ColorAnimation { target: box; property: "tint"; from: "red"; to: "#800000ff"; duration: 100 }
                PropertyAnimation { target: box; property: "area"; from: Qt.rect(1,2,4,6); to: Qt.rect(3,5,7,8); duration: 100 }
                Vector3dAnimation { target: box; property: "v"; from: Qt.vector3d(1,2,3); to: Qt.vector3d(3,5,7); duration: 100 }
            }
        }
    }''')
    for t in [.25,.5,.75,1.]:
        obj.setProperty("t",t)
        print("values",t,*obj.property("tint").getRgbF(),*obj.property("area").getRect(),*obj.property("v").toTuple(),file=out)
