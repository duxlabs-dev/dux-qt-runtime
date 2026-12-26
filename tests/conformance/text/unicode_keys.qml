import QtQuick

Window {
    visible: true
    width: 400
    height: 110
    readonly property var samples: ["é", "á́", "👍🏽", "👨🏻‍🚒", "👩‍👩‍👦", "🇺🇸🇨🇦", "한", "한", "हि", "क्ष", "हिन्दी", "❤️", "1️⃣", "1⃣", "❤︎", "a️", "☝🏽", "⛹‍♀️", "😀︎", "🫶́"]
    readonly property string word: Qt.platform.os === "osx" ? "alt" : "ctrl"
    property var input: {
        const steps = []
        for (const y of [14, 69]) {
            for (const sample of samples) {
                steps.push("call next", "key Left shift", "call selection", "key Left", "call cursor", "key Right", "call cursor")
                steps.push("key Backspace", "call edited", "call reset", "key Home", "key Right", "key Right", "key Right shift", "call selection")
                steps.push("key Home", "key Right", "key Right", "key Delete", "call edited", "call reset")
                steps.push("key Backspace " + word, "call edited", "call reset")
                steps.push("after 500", "press 29 " + y, "move 45 " + y, "move 290 " + y, "release 290 " + y, "call selection", "call report")
            }
        }
        return steps
    }
    property int index: -1
    property var field: index < samples.length ? line : area
    property var results
    function next() {
        index++
        results = [field === line ? "line" : "area", samples[index % samples.length]]
        field.forceActiveFocus()
        reset()
    }
    function reset() {
        field.text = "x " + samples[index % samples.length]
        field.cursorPosition = field.text.length
    }
    function selection() { results.push(field.selectedText) }
    function cursor() { results.push(field.cursorPosition) }
    function edited() { results.push(field.text, field.cursorPosition) }
    function report() { console.log(JSON.stringify(results)) }

    TextInput {
        id: line
        width: 400; height: 50
        font.family: "Google Sans Flex"; font.pixelSize: 36
        selectByMouse: true
    }
    TextEdit {
        id: area
        y: 55; width: 400; height: 50
        font.family: "Google Sans Flex"; font.pixelSize: 36
        selectByMouse: true
    }
}
