import QtQuick

Item {
    property bool done: false

    PathInterpolator {
        id: p
        path: Path {
            startX: 10
            startY: 20
            PathLine { x: 110; y: 20 }
            PathLine { x: 110; y: 120 }
        }
        onProgressChanged: console.log("progress", progress)
        onXChanged: console.log("x", x.toFixed(1))
        onYChanged: console.log("y", y.toFixed(1))
        onAngleChanged: console.log("angle", angle.toFixed(1))
    }
    PathInterpolator { id: none; progress: 0.5 }

    Component.onCompleted: {
        for (const n of [0, 0.25, 0.75, 1, 1.5, -0.5, 0.1]) {
            p.progress = n;
            console.log(n, p.progress, p.x.toFixed(1), p.y.toFixed(1), p.angle.toFixed(1));
        }
        console.log(none.path, none.progress, none.x, none.y, none.angle);
        done = true;
    }
}
