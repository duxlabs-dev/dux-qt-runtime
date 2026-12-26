import QtQuick

Window {
    id: window
    visible: true
    width: 400
    height: 400
    readonly property var ways: [[-26, -22], [-26, 0], [-26, -11], [-6, -5], [14, -12], [-26, -30]]
    property var input: steps()
    function steps() {
        let all = [];
        for (const [dx, dy] of ways) {
            all.push("call next", "touch press 0 300 300", "wait 60");
            for (let i = 1; i <= 10; i++)
                all.push(`touch move 0 ${300 + dx * i} ${300 + dy * i}`, "wait 10");
            all.push("wait 50", `touch release 0 ${300 + dx * 10} ${300 + dy * 10}`, "wait 30");
        }
        return all;
    }
    property int count
    function next() {
        flick.contentY = 300;
        console.log("--", ways[count++]);
    }
    component Slide: DragHandler {
        property string name
        target: null
        xAxis.enabled: true
        yAxis.enabled: false
        onActiveChanged: console.log(name, active)
    }
    Item {
        anchors.fill: parent
        Flickable {
            id: flick
            anchors.fill: parent
            contentHeight: 1000
            onDraggingChanged: console.log("list", dragging)
            Slide { name: "inner" }
        }
        Item {
            z: 50
            anchors.fill: parent
            DragHandler {
                acceptedDevices: PointerDevice.TouchScreen
                target: null
                xAxis.enabled: true
                yAxis.enabled: false
                onActiveChanged: console.log("pager", active)
            }
        }
        Slide { name: "outer" }
    }
}
