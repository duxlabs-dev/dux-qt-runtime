import QtQuick

// The word a double click takes, at every pixel. Said by the gap next to it, as fonts differ.
Window {
    id: win
    visible: true; width: 260; height: 80
    property var input: {
        const steps = []
        for (let y of [10, 40])
            for (let x = 1; x < 215; x += 1)
                steps.push("wait 3", "after 1000", `click ${x} ${y}`, "after 50", `click ${x} ${y}`, `call report${y}`)
        return steps
    }
    property var last: ["", ""]
    property int at: 0
    function report(n, t) {
        const x = at++ % 214 + 1
        const now = JSON.stringify(t.selectedText)
        if (last[n] !== now) console.log(n, t.positionAt(x, 10), now, t.cursorPosition, t.selectionStart)
        last[n] = now
    }
    function report10() { report(0, line) }
    function report40() { report(1, area) }
    TextInput { id: line; y: 2; width: 250; height: 20; selectByMouse: true; font.family: "DejaVu Sans"; font.pixelSize: 14; text: "one two-three, four_five  a.b" }
    TextEdit { id: area; y: 32; width: 250; height: 20; selectByMouse: true; font.family: "DejaVu Sans"; font.pixelSize: 14; text: "one two-three, four_five  a.b" }
}
