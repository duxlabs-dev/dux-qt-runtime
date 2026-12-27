import QtQuick

Item {
    id: root
    property bool done: false
    property bool ready: false

    component Picture: Image {
        property string name
        property string last
        // Qt repeats it for one load.
        onPaintedGeometryChanged: {
            const now = paintedWidth + " " + paintedHeight;
            if (root.ready && now !== last)
                console.log(name, now);
            last = now;
        }
    }

    Picture { id: empty; name: "empty"; width: 50; height: 50 }
    Picture { id: own; name: "own"; source: "visual_image/sample.png" }
    Picture { id: sized; name: "sized"; source: "visual_image/sample.png"; width: 50; height: 60 }
    Picture { id: fit; name: "fit"; source: "visual_image/sample.png"; width: 50; height: 60; fillMode: Image.PreserveAspectFit }
    Picture { id: late; name: "late" }

    property var steps: [
        () => {
            ready = true;
            console.log(empty.paintedWidth, own.paintedWidth, sized.paintedWidth, fit.paintedWidth);
            console.log("-- widths");
            for (const o of [empty, own, sized, fit])
                o.width = 20;
            console.log("-- heights");
            for (const o of [empty, own, sized, fit])
                o.height = 5;
        },
        () => { console.log("-- crop"); fit.fillMode = Image.PreserveAspectCrop; },
        () => { console.log("-- stretch"); fit.fillMode = Image.Stretch; },
        () => { console.log("-- source"); late.source = "visual_image/sample.png"; },
        () => { console.log("-- none"); late.source = ""; }
    ]

    Timer {
        interval: 100
        running: true
        repeat: true
        onTriggered: {
            if (root.steps.length)
                root.steps.shift()();
            else
                root.done = true;
        }
    }
}
