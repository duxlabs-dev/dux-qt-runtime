import QtQuick

Window {
    visible: true
    width: 300
    height: 80
    readonly property var drags: [3, 6, 8, 9, 12, 30]
    property var input: steps()
    function steps() {
        let all = [];
        for (const selected of [false, true])
            for (const d of drags) {
                all.push("after 1000", "call next", "press 100 20", "wait 20");
                for (let i = 1; i <= 6; i++)
                    all.push(`move ${Math.round(100 - d * i / 6)} 20`, "wait 10");
                all.push(`release ${100 - d} 20`, "call told");
            }
        return all;
    }
    property int count
    function next() {
        const d = drags[count % drags.length];
        console.log("--", d, count >= drags.length ? "in a selection" : "");
        if (count++ >= drags.length)
            field.selectAll();
        else
            field.deselect();
    }
    function told() {
        const wanted = Math.abs(field.positionAt(100, 10) - field.positionAt(100 - drags[(count - 1) % drags.length], 10));
        console.log(field.selectedText.length === wanted, field.selectedText.length > 0 === wanted > 0);
    }
    TextInput {
        id: field
        focus: true
        width: 300
        height: 40
        font.pixelSize: 14
        text: "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii"
    }
}
