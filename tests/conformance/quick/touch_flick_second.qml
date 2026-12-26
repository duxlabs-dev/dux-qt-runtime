import QtQuick

// A second finger comes and goes, before and while the first drags.
Window {
    visible: true
    width: 400
    height: 200
    property var lists: [taps, delays]
    property Flickable now: taps
    property real last: 0
    property var input: [].concat(...[0, 1].map(n => [...round(n, true), ...round(n, false)]))
    function round(n, early) {
        const x = 20 + n * 200;
        const second = [`touch press 1 ${x + 100} 60`, "wait 20", `touch release 1 ${x + 100} 60`, "wait 20", "call at"];
        return [
            `call start${n}`, `touch press 0 ${x} 180`, "wait 20",
            ...(early ? second : []), ...slide(x, 180), "call at",
            ...(early ? [] : second), ...slide(x, 130), "call at",
            "wait 200", `touch release 0 ${x} 80`, "wait 20", "call at", "wait 30"
        ];
    }
    function slide(x, from) {
        return [].concat(...[1, 2, 3, 4, 5].map(i => [`touch move 0 ${x} ${from - i * 10}`, "wait 20"]));
    }
    function start(n) { now = lists[n]; now.contentY = last = 0; console.log("--", n); }
    function start0() { start(0); }
    function start1() { start(1); }
    function at() {
        console.log(now.dragging ? "drags" : "rests", now.contentY > last ? "further" : "there");
        last = now.contentY;
    }

    component Row: Rectangle {
        required property int index
        width: 180
        height: 40
    }
    ListView {
        id: taps
        width: 180
        height: 200
        model: 50
        onDraggingChanged: console.log("dragging", dragging)
        delegate: Row {
            TapHandler { onTapped: console.log("tapped", index); onCanceled: console.log("canceled", index) }
        }
    }
    ListView {
        id: delays
        x: 200
        width: 180
        height: 200
        model: 50
        pressDelay: 2000
        onDraggingChanged: console.log("dragging", dragging)
        delegate: Row {
            MouseArea { anchors.fill: parent; onPressed: console.log("pressed", index); onClicked: console.log("clicked", index) }
        }
    }
}
