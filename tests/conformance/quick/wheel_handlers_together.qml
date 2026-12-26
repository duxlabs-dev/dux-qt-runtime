import QtQuick

// All handlers of an item hear of a wheel. Those around it do unless one of them blocks, whatever it accepts.
Window {
    width: 300; height: 200; visible: true
    component Turns: WheelHandler {
        property string name
        property bool takes: true
        acceptedDevices: PointerDevice.AllDevices
        target: null
        onActiveChanged: console.log(name, "active", active)
        onWheel: e => { console.log(name, e.phase, e.accepted); e.accepted = takes }
    }
    Turns { name: "around" }
    Item { width: 100; height: 100
        Turns { name: "a1" }
        Turns { name: "a2"; blocking: false }
        Turns { name: "a3" }
        Turns { name: "off"; enabled: false }
    }
    Item { x: 100; width: 100; height: 100
        Turns { name: "b1"; blocking: false }
        Turns { name: "b2"; takes: false }
    }
    Item { x: 200; width: 100; height: 100
        Turns { name: "sideways"; orientation: Qt.Horizontal }
        Turns { name: "upright" }
        Item { anchors.fill: parent; Turns { name: "inside"; blocking: false } }
    }
    property list<string> input: [
        "wheel 50 50 0 120", "wheel 150 50 0 -120", "wheel 250 50 0 120", "wheel 250 50 -120 0",
        "wheel 50 50 0 20 0 10 begin", "wheel 50 50 0 20 0 10 update", "wheel 50 50 0 0 end",
        "wheel 150 50 0 20 0 10 begin", "wheel 150 50 0 0 end"
    ]
}
