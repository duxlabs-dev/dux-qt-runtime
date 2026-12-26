import QtQuick

Item {
    TextInput { id: line }
    TextEdit { id: doc }
    TextInput { id: password; echoMode: TextInput.Password }
    TextInput { id: fixed; readOnly: true }
    Component.onCompleted: {
        for (const f of [line, doc, password, fixed]) {
            f.text = "a😀bcd"
            f.cursorPosition = 1
            f.cut()
            console.log("cut", f.text, f.cursorPosition, f.canUndo)
            f.cut()
            console.log("again", f.text, f.cursorPosition)
            f.undo()
            console.log("undo", f.text, f.cursorPosition)
        }
        Qt.quit()
    }
}
