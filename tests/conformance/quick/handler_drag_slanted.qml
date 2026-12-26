import QtQuick

Window {
    width: 600
    height: 300
    visible: true
    property var paths: [
        [[20, 12], [20, 18]],
        [[14, 14], [20, 20]],
        [[13, 14], [16, 20]],
        [[14, 13], [20, 16]],
        [[9, 12], [9, 20]],
        [[12, 9], [20, 9]],
        [[30, 5], [30, 25], [30, 40], [30, 50]],
        [[60, 14], [20, 14], [5, 14], [5, 20]],
        [[2, 14], [40, 14], [80, 14]],
        [[-20, -12], [-20, -30], [-20, -40]],
        [[90, 17]]
    ]
    property var input: steps()
    function steps() {
        let all = [];
        for (const x of [100, 300, 500])
            for (const path of paths) {
                const to = path.map(p => `${x + p[0]} ${100 + p[1]}`);
                all = all.concat(["call next", `press ${x} 100`], to.map(p => "move " + p), ["release", "wait 20", `touch press 1 ${x} 100`, "wait 20"]);
                to.forEach(p => all.push("touch move 1 " + p, "wait 20"));
                all.push(`touch release 1 ${to[to.length - 1]}`, "wait 20");
            }
        return all;
    }
    property int count
    function next() {
        console.log("--", JSON.stringify(paths[count++ % paths.length]));
    }
    component Slide: Item {
        id: slide
        required property string name
        property alias acrossToo: handler.xAxis
        property alias downToo: handler.yAxis
        width: 200
        height: 300
        MouseArea {
            anchors.fill: parent
            onClicked: console.log("clicked")
            onCanceled: console.log("canceled")
        }
        DragHandler {
            id: handler
            target: null
            onActiveChanged: console.log(slide.name, active, translation.x, translation.y)
        }
    }
    Slide {
        name: "down"
        acrossToo.enabled: false
    }
    Slide {
        x: 200
        name: "across"
        downToo.enabled: false
    }
    Slide {
        x: 400
        name: "nowhere"
        acrossToo.enabled: false
        downToo.enabled: false
    }
}
