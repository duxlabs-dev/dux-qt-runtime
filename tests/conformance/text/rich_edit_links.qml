// Links of a TextEdit under the mouse.
import QtQuick

Window {
    id: window
    width: 300
    height: 200
    visible: true

    property list<string> input: [
        "move 2 8", "cursor", "move 30 8", "cursor", "click 30 8", "move 250 190",
        "move 30 58", "cursor", "click 30 58", "press 30 58", "move 36 58", "move 45 58", "release 45 58", "move 250 190",
        "move 2 108", "cursor", "move 30 108", "cursor", "click 30 108", "move 250 190", "call report",
    ]
    function report() { console.log(edit.cursorPosition, fixed.selectedText, plain.cursorPosition) }

    component T: TextEdit {
        textFormat: TextEdit.RichText
        font { family: "Google Sans Flex"; pixelSize: 16 }
        text: "ab <a href='u'>linklink</a> <a href='v'>cd</a>"
        onLinkActivated: link => console.log("activated", link)
        onLinkHovered: link => console.log("hovered", JSON.stringify(link), JSON.stringify(hoveredLink))
    }
    T { id: edit }
    T { id: fixed; y: 50; readOnly: true }
    T { id: plain; y: 100; selectByMouse: false; readOnly: true }
}
