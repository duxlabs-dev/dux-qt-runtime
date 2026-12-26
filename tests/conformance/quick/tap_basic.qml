import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["press 10 10", "release", "press 10 10", "release", "after 600", "press 10 10", "move 40 10", "release", "after 600", "press 10 10", "move 150 10", "release", "after 600", "click 10 10 right"]
    Item {
        width: 100; height: 100
        TapHandler {
            onPressedChanged: console.log("pressed", pressed, active)
            onActiveChanged: console.log("active", active)
            onTapped: (p, b) => console.log("tapped", p.position, b, tapCount)
            onSingleTapped: (p, b) => console.log("single", tapCount)
            onDoubleTapped: (p, b) => console.log("double", tapCount)
            onCanceled: p => console.log("canceled")
            onTapCountChanged: console.log("count", tapCount)
            onLongPressed: console.log("long")
            onGrabChanged: (t, p) => console.log("grab", t)
        }
    }
}
