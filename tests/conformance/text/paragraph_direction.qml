import QtQuick

Window {
    visible: true
    width: 640
    height: 110
    readonly property var samples: ["שלום\nlines", "hello\nשלום", "hello\nlines", "שלום\nעברית", "עלend.👍🏽pastedñעלשלוםtwo\nlines", "שלום\nhello\nlines", "hello\nשלום\nlines", "hello\nhello\nשלום", "שלום\n123", "שלום\n", "שלום\nabc def", "abc def\nאב גד", "abc def", "אב גד", "שלום\nhello\nשלום", "مرحبا\nhello", "\nשלום", "123\nשלום", "  \nשלום", "\n\nשלום"]
    property var input: {
        const steps = []
        const word = Qt.platform.os === "osx" ? "alt" : "ctrl"
        for (const sample of samples) {
            steps.push("call next")
            for (const modifier of [word, "", "shift"]) {
                for (const key of ["Right", "Left"]) {
                    steps.push("call reset")
                    for (let i = 0; i < 3; i++)
                        steps.push(("key " + key + " " + modifier).trim(), "call record")
                }
            }
            steps.push("call report")
        }
        return steps
    }
    property int index: -1
    property var results
    function next() {
        area.text = samples[++index]
        results = [index, area.horizontalAlignment]
    }
    function reset() { area.cursorPosition = area.length }
    function record() { results.push(area.cursorPosition, area.cursorRectangle.x > 320, area.selectedText) }
    function report() { console.log(JSON.stringify(results)) }

    TextEdit {
        id: area
        anchors.fill: parent
        focus: true
        font.pixelSize: 20
        wrapMode: TextEdit.Wrap
    }
}
