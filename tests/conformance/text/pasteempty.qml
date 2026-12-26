import QtQuick

Item {
    TextInput { id: line }
    TextEdit { id: doc }
    TextInput { id: password; echoMode: TextInput.Password }
    TextInput { id: fixed; readOnly: true }

    Component.onCompleted: {
        for (const f of [line, doc, password, fixed]) {
            f.text = "abcd"
            f.select(1, 3)
            f.paste()
            console.log("paste", f.text, f.cursorPosition, f.selectionStart, f.selectionEnd)
        }
        Qt.quit()
    }
}
