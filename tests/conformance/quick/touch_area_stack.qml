import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 10 10", "wait 30", "touch press 1 20 20", "wait 30", "touch release 1 20 20", "wait 30", "touch release 0 10 10", "wait 30", "touch press 0 110 10", "wait 30", "touch move 0 110 20", "wait 30", "touch release 0 110 20", "wait 30", "click 10 10", "click 10 10 right"]
    component Area: MultiPointTouchArea {
        property string name
        width: 100; height: 200
        onPressed: p => console.log(name, "pressed", p.map(p => p.x + " " + p.sceneX))
        onUpdated: p => console.log(name, "updated", p.map(p => p.x + " " + p.sceneX))
        onReleased: p => console.log(name, "released", p.length)
    }
    Area { name: "under" }
    Area { name: "over"; maximumTouchPoints: 1 }
    Area { name: "right"; x: 100 }
}
