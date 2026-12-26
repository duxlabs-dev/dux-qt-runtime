import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 300
    height: 200
    // Where the mouse goes after the press, each time from there, and how long it waits first.
    readonly property var ways: [[0, 8], [0, 9, 10], [0, 11], [0, 12, 5], [850, 8, 6, 12]]
    function fields() { return [plain, lines, listening]; }
    property var input: steps()
    function steps() {
        let all = [];
        fields().forEach((f, n) => {
            const y = 10 + 50 * n;
            for (const [first, ...to] of ways) {
                if (first && f === lines)
                    continue;
                all.push("after 420", "call next", `press 100 ${y}`, "call told", "wait " + first);
                for (const d of to)
                    all.push(`move ${100 - d} ${y}`, "wait 10", "call told");
                all.push(`release ${100 - to[to.length - 1]} ${y}`, "call told");
            }
        });
        return all;
    }
    property int count
    property Item f
    property var way
    property int step
    function next() {
        const long = ways.length;
        const n = count < long ? 0 : count < 2 * long - 1 ? 1 : 2;
        f = fields()[n];
        way = ways[count++ - [0, long, 2 * long - 1][n]];
        step = 0;
        f.select(3, 3);
        console.log("--", ["field", "area", "listening"][n], way);
    }
    function told() {
        const to = way[Math.min(step++, way.length - 1)];
        const at = step === 1 ? 0 : to;
        const y = 10 - f.y % 10;
        const selected = f.selectedText.length > 0;
        const caret = [3, f.positionAt(100, y), f.positionAt(100 - at, y)].indexOf(f.cursorPosition);
        console.log(selected ? "selects" : "nothing", ["caret as before", "at the press", "at the mouse"][caret]);
    }
    component Line: T.TextField {
        width: 300
        height: 40
        font.pixelSize: 14
        text: "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii"
    }
    Line { id: plain }
    T.TextArea {
        id: lines
        y: 50
        width: 300
        height: 40
        font.pixelSize: 14
        text: plain.text
    }
    Line {
        id: listening
        y: 100
        onPressAndHold: console.log("held")
    }
}
