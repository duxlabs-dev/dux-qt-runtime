import QtQuick
import QtQuick.Controls.Basic
Window {
    visible: true; width: 420; height: 180
    property var input: ["click 120 60", "call report", "after 500", "press 11 12", "move 110 66", "release 110 66", "call report",
                         "click 316 60", "call report", "after 500", "press 211 12", "move 310 66", "release 310 66", "call report"]
    Flickable {
        id: viewport; width: 160; height: 80; clip: true
        contentWidth: width
        TextArea.flickable: TextArea {
            id: notes; wrapMode: TextEdit.Wrap
            background: null
            text: "short"
        }
    }
    ScrollView {
        id: scroll; x: 200; width: 160; height: 80
        TextArea { id: other; text: notes.text; wrapMode: TextEdit.Wrap }
    }
    function report() {
        for (let a of [notes,other])
            console.log(a.activeFocus,a.cursorPosition,a.selectionStart,a.selectionEnd,a.selectedText.length)
    }
}
