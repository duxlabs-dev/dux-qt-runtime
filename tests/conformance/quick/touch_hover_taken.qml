import QtQuick

Window {
    visible: true
    width: 300
    height: 250
    readonly property var paths: ({
        "tap": ["press 0 150 100", "release 0 150 100"],
        "taken by the handler, lifted within": ["press 0 150 100", "move 0 130 100", "move 0 110 100", "move 0 90 100", "release 0 90 100"],
        "taken by the handler, lifted outside": ["press 0 150 100", "move 0 130 100", "move 0 110 100", "move 0 110 200", "release 0 110 200"]
    })
    property var input: steps()
    function steps() {
        let all = [];
        for (const name in paths) {
            all.push("call next");
            for (const step of paths[name])
                all.push("touch " + step, "wait 30");
            all.push("wait 30", "call told");
        }
        return all;
    }
    property int count
    function next() { console.log("--", Object.keys(paths)[count++]); }
    property bool tip
    function told() { console.log("tip", tip, "hovered", area.containsMouse); }
    Flickable {
        id: flick
        y: 50
        width: 300
        height: 100
        contentHeight: 300
        onMovementEnded: contentY = 0
        DragHandler {
            target: null
            yAxis.enabled: false
            onActiveChanged: console.log("dragged", active)
        }
        MouseArea {
            width: 300
            height: 300
            id: area
            hoverEnabled: true
            onEntered: tip = true
            onExited: tip = false
            onPressed: console.log("pressed")
            onReleased: console.log("released")
            onCanceled: console.log("canceled")
        }
    }
}
