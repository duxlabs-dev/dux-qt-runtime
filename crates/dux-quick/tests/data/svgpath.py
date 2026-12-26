from pathlib import Path
from qt import make

paths = [
    "M0 0 L100 0 L100 50", "M0 0h30v20h-30z", "M0,0q100,0 100,100",
    "M0 0 C100 0 100 0 100 100", "M0 0 Q25 50 50 0 T100 0",
    "M0 0 c10 -20 40 -20 50 0 s40 20 50 0",
    "M0 0 A50 50 0 0 1 50 50", "M0 0 a40 20 30 1 0 60 20",
    "M0 0 L20 10 Q40 90 60 20 C90 10 80 0 100 80",
    "M0 0 1e2-20 100 10 M50 50l-10 -20",
]
shapes = [
    "PathLine { relativeX: 20; relativeY: 10 }",
    "PathQuad { x: 100; y: 100; controlX: 100; controlY: 0 }",
    "PathCubic { x: 100; y: 100; control1X: 100; control2X: 100 }",
    "PathArc { x: 50; y: 50; radiusX: 50; radiusY: 50 }",
    "PathAngleArc { centerX: 10; centerY: 10; radiusX: 10; radiusY: 10; sweepAngle: 90 }",
    "PathRectangle { x:10; y:10; width:60; height:40; radius:5 }",
    "PathPolyline { path: [Qt.point(10,10),Qt.point(20,20)] }",
    "PathMultiline { paths: [[Qt.point(0,0),Qt.point(10,0)], [Qt.point(20,0),Qt.point(30,0)]] }"
]
with Path(__file__).with_suffix(".txt").open("w") as out:
    for i,expr in enumerate(paths+shapes):
        code='PathSvg { path: "'+expr+'" }' if i<len(paths) else expr
        obj=make('''Item {
            id: box
            property real t: 0
            AnimationController {
                progress: box.t
                animation: PathAnimation {
                    target: box; duration: 1000; orientation: PathAnimation.RightFirst
                    path: Path { '''+code+''' }
                }
            }
        }''')
        print(expr if i<len(paths) else str(i-len(paths)),file=out)
        for t in [.125,.25,.375,.5,.625,.75,.875,1.]:
            obj.setProperty("t",t)
            print(t,obj.x(),obj.y(),obj.rotation(),file=out)
