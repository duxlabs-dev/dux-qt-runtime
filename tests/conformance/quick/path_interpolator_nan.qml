import QtQuick

// What PathInterpolator says of a path without numbers, and of a progress that is set again from a handler.
Item {
    property bool done: false

    PathInterpolator { id: nowhere; path: Path { startX: NaN; startY: 3 } }
    PathInterpolator { id: noStart; progress: 0.5; path: Path { startX: NaN; startY: 3; PathLine { x: 10; y: 0 } } }
    PathInterpolator {
        id: gap
        progress: 0.5
        path: Path { startX: 5; startY: 3; PathLine { x: NaN; y: 9 } PathLine { x: Infinity; y: 9 } PathLine { x: 25; y: 3 } }
        onXChanged: console.log("gap", x.toFixed(1))
    }
    PathInterpolator {
        id: again
        path: Path { startX: 0; startY: 0; PathLine { x: 100; y: 200 } }
        onXChanged: { console.log("x", x.toFixed(1)); if (x > 40) progress = 0.25 }
        onYChanged: console.log("y", y.toFixed(1))
    }

    Component.onCompleted: {
        for (const p of [nowhere, noStart, gap])
            console.log(p.x.toFixed(1), p.y.toFixed(1), p.angle.toFixed(1));
        nowhere.progress = 0.5;
        console.log(nowhere.x, nowhere.y);
        again.progress = 0.5;
        console.log(again.x.toFixed(1), again.y.toFixed(1), again.progress);
        done = true;
    }
}
