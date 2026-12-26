import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true; width: 420; height: 200
    property var input: ["call report", "call fill", "call report", "call home", "call report", "call shrink", "call report"]
    property string description: "short"
    Flickable {
        id: view; width: 160; height: 80; clip: true
        contentWidth: width
        TextArea.flickable: TextArea {
            id: notes
            wrapMode: TextEdit.Wrap
            text: description
            onTextChanged: description = text
            background: Rectangle {}
        }
    }
    ScrollView {
        id: scroll; x: 200; width: 160; height: 80
        TextArea { id: editor; text: notes.text; wrapMode: notes.wrapMode }
    }
    function report() {
        for (let f of [view,scroll.contentItem]) {
            let a = f === view ? notes : editor
            let bg = a.background
            console.log(a.parent === f.contentItem, f.TextArea.flickable === a, bg.parent === f,
                        bg.width, bg.height, bg.y, a.width, a.height === Math.max(f.height, a.implicitHeight))
            console.log(f.contentWidth === a.implicitWidth, f.contentHeight === a.implicitHeight,
                        f.contentHeight > f.height, f.contentY > 0, a.cursorPosition)
        }
        console.log(scroll.contentHeight === editor.implicitHeight, scroll.contentWidth === editor.implicitWidth)
    }
    function fill() {
        notes.text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine"
        notes.cursorPosition = notes.length
        editor.cursorPosition = editor.length
    }
    function home() { notes.cursorPosition = 0; editor.cursorPosition = 0 }
    function shrink() { notes.text = "short" }
}
