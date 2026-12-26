import QtQuick

Window {
    visible: true
    width: 400
    height: 200
    readonly property var paths: ({
        "both at once": ["press 0 40 40 press 1 80 40", "move 0 40 70 move 1 80 70", "move 0 40 100 move 1 80 100", "release 0 40 100 release 1 80 100"],
        "one after the other": ["press 0 40 40", "press 1 80 40", "move 0 40 46 move 1 80 46", "release 1 80 46", "move 0 40 90", "move 0 40 120", "release 0 40 120"],
        "another while it drags": ["press 0 40 40", "move 0 40 70", "move 0 40 90", "press 1 80 40", "move 0 40 100", "release 1 80 40", "move 0 40 130", "move 0 40 170", "release 0 40 170"],
        "another beside it": ["press 0 40 40 press 1 240 40", "move 0 40 70 move 1 240 70", "move 0 40 100 move 1 240 100", "release 0 40 100 release 1 240 100"],
        "both on a pinch, and a third": ["press 0 220 40 press 1 280 40", "move 0 210 40 move 1 310 40", "move 0 205 40 move 1 330 40", "press 2 260 100", "move 0 205 60 move 1 330 60", "release 0 205 60 release 1 330 60 release 2 260 100"]
    })
    property var input: steps()
    function steps() {
        let all = [];
        for (const name in paths) {
            all.push("call next");
            for (const step of paths[name])
                all.push("touch " + step, "wait 30", "call told");
        }
        return all;
    }
    property int count
    function told() { console.log(drag.active, pinch.active); }
    function next() { console.log("--", Object.keys(paths)[count++]); }
    Item {
        width: 200
        height: 200
        DragHandler {
            id: drag
            target: null
            onActiveChanged: console.log("drag", active)
        }
    }
    Item {
        x: 200
        width: 200
        height: 200
        PinchHandler {
            id: pinch
            target: null
            onActiveChanged: console.log("pinch", active)
            onActiveScaleChanged: console.log("scale", activeScale.toFixed(2))
        }
    }
}
