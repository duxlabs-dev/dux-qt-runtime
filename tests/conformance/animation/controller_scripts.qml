import QtQuick

// A controller covers a single loop, and a script runs when `progress` goes past it, in either direction.
Item {
    id: root

    property var said: []
    property real v: -1

    component Say: ScriptAction { property string what; script: root.said.push(what) }
    component Move: NumberAnimation { target: root; property: "v"; from: 0; to: 100; duration: 100 }

    AnimationController {
        id: leaf
        animation: Move { loops: 3 }
    }
    AnimationController {
        id: sequence
        animation: SequentialAnimation {
            loops: 4
            Say { what: "a" }
            Move {}
            Say { what: "b" }
            PauseAnimation { duration: 100 }
            Say { what: "c" }
            PauseAnimation { duration: 100 }
            Say { what: "d" }
        }
    }
    AnimationController {
        id: inner
        animation: SequentialAnimation {
            SequentialAnimation { loops: 3; Move { duration: 50 } PauseAnimation { duration: 50 } }
            PauseAnimation { duration: 100 }
        }
    }
    AnimationController {
        id: jumping
        animation: SequentialAnimation {
            Move {}
            ScriptAction { script: jumping.progress = 0.25 }
            PauseAnimation { duration: 100 }
        }
    }
    function go(name, controller, steps) {
        for (const p of steps) {
            said = []
            controller.progress = p
            console.log(name, p, "to", controller.progress, "v", v.toFixed(0), "ran", said.join(" ") || "none")
        }
    }
    Component.onCompleted: {
        console.log("created:", said.join(" "))
        go("leaf", leaf, [0.5, 1])
        go("sequence", sequence, [0.2, 0.5, 0.9, 0.5, 0.2, 1])
        go("inner", inner, [0.35, 0.05, 0.9, 0.3])
        go("jumping", jumping, [0.75])
        Qt.quit()
    }
}
