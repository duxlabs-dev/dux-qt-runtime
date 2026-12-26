import QtQuick

Window {
    id: window
    visible: true
    width: 200
    height: 400
    property var input: ["touch press 0 40 20", "wait 20", ...slide(16), "call told", "touch release 0 40 340", "wait 20"]
    property var seen: []
    property double last
    property real at: 20
    function slide(n) {
        let all = [];
        for (let i = 1; i <= n; i++)
            all.push(`touch move 0 40 ${20 + i * 20}`, "wait 20");
        return all;
    }
    function moved(y, velocity) {
        const now = Date.now();
        if (y > at && velocity > 0)
            seen.push(velocity * (now - last) / 1000 / (y - at));
        [at, last] = [y, now];
    }
    function told() {
        const usual = seen.sort((a, b) => a - b)[Math.floor(seen.length / 2)];
        console.log("less than its speed", usual < 0.85, usual > 0.5);
    }
    Item {
        width: 200
        height: 400
        PointHandler { onPointChanged: window.moved(point.position.y, point.velocity.y) }
    }
}
