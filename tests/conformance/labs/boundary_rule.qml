import QtQuick
import Qt.labs.animation

Item {
    id: root
    property bool done: false
    property int whole: 3
    onWholeChanged: console.log("whole", whole)
    BoundaryRule on whole { id: steps; maximum: 10; maximumOvershoot: 8 }

    Item {
        id: a
        onXChanged: console.log("x", x.toFixed(3))
        BoundaryRule on x {
            id: rule
            minimum: -50
            maximum: 100
            minimumOvershoot: 40
            maximumOvershoot: 40
            onCurrentOvershootChanged: console.log("overshoot", currentOvershoot.toFixed(3))
            onPeakOvershootChanged: console.log("peak", peakOvershoot.toFixed(3))
            onReturnedToBounds: console.log("returned")
        }
    }
    Item { id: early; x: 150; BoundaryRule on x { id: late; maximum: 100 } }
    BoundaryRule { id: loose }

    Component.onCompleted: {
        const say = (what, f) => { console.log("--", what); f(); };
        for (const k of Object.keys(loose)) {
            if (typeof loose[k] !== "function" && k !== "easing")
                console.log(k, loose[k]);
        }
        console.log(loose.easing.type, BoundaryRule.None, BoundaryRule.Peak, loose.returnToBounds());
        console.log(early.x, late.currentOvershoot, late.returnToBounds());
        rule.returnDuration = 0;
        for (const x of [10, 100, 101, 110, 150, 200, 1000, 90, -49, -60, -55, 105, -100, -1000])
            say("x " + x, () => { a.x = x; });
        say("return", () => { console.log(rule.returnToBounds(), rule.returnToBounds()); });
        say("peak", () => {
            rule.overshootFilter = BoundaryRule.Peak;
            rule.overshootScale = 1;
            for (const x of [120, 130, 125, 110, 99, 120])
                a.x = x;
        });
        say("easing", () => {
            rule.easing.type = Easing.Linear;
            rule.overshootFilter = BoundaryRule.None;
            a.x = 110;
        });
        say("off", () => {
            rule.enabled = false;
            a.x = 500;
            rule.enabled = true;
            console.log(rule.currentOvershoot);
        });
        say("no room", () => { rule.maximumOvershoot = 0; a.x = 600; });
        say("whole", () => { root.whole = 12; root.whole = 100; root.whole = 7; });
        done = true;
    }
}
