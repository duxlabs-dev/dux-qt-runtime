import QtQuick

Window {
    width: 300
    height: 60
    visible: true
    readonly property string word: Qt.platform.os === "osx" ? "alt" : "ctrl"
    readonly property var paths: [
        ["Delete " + word, "Delete"],
        ["Delete " + word, "Delete " + word],
        ["Delete " + word, "X"],
        ["Delete " + word, "Right", "X"],
        ["Delete " + word, "Right", "Delete"],
        ["Backspace " + word, "Backspace"],
        ["Backspace " + word, "X", "Y"],
        ["Backspace " + word, "Left", "X"],
        ["X", "Delete " + word],
        ["X", "Delete " + word, "Left", "Y"],
        ["Delete", "Delete " + word],
        ["Right shift", "Right shift", "Delete", "X"],
        ["Right shift", "Right shift", "Delete", "Right", "X"],
        ["Right shift", "Right shift", "Delete", "Delete"],
        ["Right shift", "Right shift", "X", "Right", "Y"],
        ["Right shift", "Delete", "Right shift", "Delete"],
        ["Right shift", "Delete", "Right", "Right shift", "X"],
        ["Delete " + word, "Z ctrl", "Right shift", "X"]
    ]
    property var input: steps()
    function steps() {
        let all = [];
        for (const p of paths) {
            all.push("call next");
            for (const key of [...p, "Z ctrl", "Z ctrl", "Z ctrl"])
                all.push("key " + key, "call tell");
        }
        return all;
    }
    property int count
    function next() {
        console.log("--", paths[count++].join(", ").replace(/alt/g, "ctrl"));
        field.text = "one two three four";
        field.cursorPosition = 8;
    }
    function tell() {
        console.log(JSON.stringify(field.text), field.cursorPosition, JSON.stringify(field.selectedText));
    }
    TextInput {
        id: field
        focus: true
        width: 300
    }
}
