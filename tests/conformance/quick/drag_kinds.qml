import QtQuick

Window {
    visible: true
    width: 400
    height: 400
    property var input: steps()
    function steps() {
        let all = [];
        for (let y = 50; y < 400; y += 100)
            for (const how of ["touch", "mouse"]) {
                all.push("call next");
                const put = (what, x) => all.push(how === "touch" ? `touch ${what} 0 ${x} ${y}` : `${what} ${x} ${y}`, "wait 20");
                put("press", 50);
                for (let x = 70; x <= 150; x += 20)
                    put("move", x);
                put("release", 150);
            }
        return all;
    }
    property int count
    function next() { console.log("--", ["plain", "of one kind", "plain within another", "another within plain"][count >> 1], count++ % 2 ? "mouse" : "touch"); }
    component Slide: DragHandler {
        property real last
        target: null
    }
    Item {
        width: 400
        height: 100
        DragHandler { target: null; onActiveChanged: console.log("outer", active) }
        Item {
            anchors.fill: parent
            DragHandler { target: null; onActiveChanged: console.log("inner", active) }
        }
    }
    Item {
        y: 100
        width: 400
        height: 100
        Slide { onActiveChanged: console.log("outer", active) }
        Item {
            anchors.fill: parent
            Slide { onActiveChanged: console.log("inner", active) }
        }
    }
    Item {
        y: 200
        width: 400
        height: 100
        Slide { onActiveChanged: console.log("outer", active) }
        Item {
            anchors.fill: parent
            DragHandler { target: null; onActiveChanged: console.log("inner", active) }
        }
    }
    Item {
        y: 300
        width: 400
        height: 100
        DragHandler { target: null; onActiveChanged: console.log("outer", active) }
        Item {
            anchors.fill: parent
            DragHandler { property real last; target: null; onActiveChanged: console.log("inner", active) }
        }
    }
}
