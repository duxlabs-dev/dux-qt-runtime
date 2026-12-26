import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 10 10", "move 60 10", "release", "press 110 10", "move 160 10", "release", "press 110 10", "move 160 60", "release", "press 10 110", "move 90 110", "move 150 110", "move 90 110", "release", "press 110 110", "move 150 150", "release"]
    component Box: Rectangle {
        id: box; property int policy; width: 100; height: 100
        TapHandler {
            gesturePolicy: box.policy
            onPressedChanged: console.log(box.policy, "pressed", pressed)
            onTapped: p => console.log(box.policy, "tapped", p.position)
            onCanceled: console.log(box.policy, "canceled")
        }
    }
    Box { policy: TapHandler.DragThreshold }
    Box { x: 100; policy: TapHandler.WithinBounds }
    Box { y: 100; policy: TapHandler.ReleaseWithinBounds }
    Box { x: 100; y: 100; policy: TapHandler.DragWithinBounds }
}
