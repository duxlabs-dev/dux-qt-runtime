import QtQuick
import QtQuick.Controls.Material
Window {
    width: 500; height: 400; visible: true
    TextField { id: field; font.pixelSize: 16; placeholderText: "Title" }
    Flickable {
        id: view; y: 100; width: 220; height: 120
        TextArea.flickable: TextArea { id: area; font.pixelSize:16; placeholderText: "Notes"; wrapMode: TextEdit.Wrap }
    }
    property var input: ["call report", "call clipped", "call report", "click 50 32", "call caret", "click 60 150", "call caret"]
    function clipped() { field.clip = true; view.clip = true }
    function report() {
        for (let f of [field, area])
            console.log(f.clip, f.topInset, f.topPadding, f.bottomPadding, f.implicitHeight, f.background.y, f.cursorDelegate !== null)
    }
    function caret() {
        for (let f of [field,area]) {
            for (let c of f.children) {
                if (c.width === 2 && c.height > 0)
                    console.log(f === field, c.color, c.visible)
            }
        }
    }
}
