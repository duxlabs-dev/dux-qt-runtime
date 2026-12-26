import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["click 10 10", "click 10 10", "click 10 10", "after 500", "click 10 10", "click 30 10", "after 500", "click 150 10", "click 150 10"]
    component Area: MouseArea {
        onPressed: console.log("pressed")
        onReleased: console.log("released")
        onClicked: m => console.log("clicked", m.isClick)
    }
    Area { width: 100; height: 100; onDoubleClicked: m => console.log("double", m.x, m.accepted, pressed) }
    Area { x: 100; width: 100; height: 100 }
}
