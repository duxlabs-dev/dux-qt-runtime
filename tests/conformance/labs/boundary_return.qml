import QtQuick
import Qt.labs.animation

Item {
    id: root
    property bool done: false
    property real last: 1000
    property bool steady: true
    property int seen: 0

    Item {
        id: a
        onXChanged: {
            // Always closer to the bound, in steps that depend on the frames.
            if (root.last > 100 && x > root.last)
                root.steady = false;
            ++root.seen;
            root.last = x;
        }
        BoundaryRule on x {
            id: rule
            maximum: 100
            maximumOvershoot: 40
            returnDuration: 150
            onCurrentOvershootChanged: console.log("overshoot", currentOvershoot, a.x.toFixed(3))
            onPeakOvershootChanged: console.log("peak", peakOvershoot)
            onReturnedToBounds: {
                console.log("returned", a.x, root.steady, root.seen > 3);
                root.done = true;
            }
        }
    }
    Component.onCompleted: {
        a.x = 150;
        console.log(rule.returnToBounds(), a.x);
    }
}
