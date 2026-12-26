import QtQuick

Window {
    visible: true
    width: 400
    height: 400
    readonly property var ways: [[-10, -9], [-9, -10], [-10, -2], [-3, -3], [-30, -26]]
    property var input: steps()
    function steps() {
        let all = [];
        for (const [dx, dy] of ways) {
            all.push("call next", "touch press 0 300 300", "wait 20");
            for (let i = 1; i <= 8; i++)
                all.push(`touch move 0 ${300 + dx * i} ${300 + dy * i}`, "wait 20");
            all.push("wait 120", `touch release 0 ${300 + dx * 8} ${300 + dy * 8}`, "wait 100");
        }
        return all;
    }
    property int count
    function next() {
        flick.contentY = 300;
        console.log("--", ways[count++]);
    }
    Item {
        anchors.fill: parent
        Flickable {
            id: flick
            anchors.fill: parent
            contentHeight: 1000
            onDraggingChanged: console.log("list", dragging)
            DragHandler {
                target: null
                yAxis.enabled: false
                onActiveChanged: console.log("inner", active)
            }
        }
        DragHandler {
            target: null
            yAxis.enabled: false
            onActiveChanged: console.log("outer", active)
        }
    }
}
