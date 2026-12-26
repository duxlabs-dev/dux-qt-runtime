import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["click 10 10", "after 500", "click 110 10", "after 500", "click 110 60", "click 110 60", "after 500", "press 110 60", "wait 120", "release"]
    component Area: MouseArea {
        pressAndHoldInterval: 60
        onPressed: m => console.log(objectName, "pressed", m.accepted)
        onReleased: m => console.log(objectName, "released")
    }
    Area {
        objectName: "under"; width: 200; height: 100
        onClicked: m => console.log("under clicked", m.x, m.y, m.accepted)
        onDoubleClicked: m => console.log("under double", m.x, m.accepted)
        onPressAndHold: m => console.log("under held", m.x, m.accepted)
    }
    Area {
        objectName: "refuses"; width: 100; height: 50
        onPressed: m => m.accepted = false
        onClicked: console.log("never")
    }
    Area {
        objectName: "composed"; x: 100; width: 100; height: 100; propagateComposedEvents: true
        onClicked: m => { console.log("composed clicked", m.accepted, m.y); m.accepted = m.y < 50 }
        onDoubleClicked: m => { console.log("composed double"); m.accepted = false }
        onPressAndHold: m => { console.log("composed held"); m.accepted = false }
    }
}
