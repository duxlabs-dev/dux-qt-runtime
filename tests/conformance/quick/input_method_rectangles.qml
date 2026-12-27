import QtQuick

// Where the input method is told that the caret and the other end of the selection are, in the window.
Window {
    visible: true; width: 300; height: 200
    FontLoader { id: font; source: "../fonts/GoogleSansFlex-500.ttf" }
    TextInput {
        id: field; x: 40; y: 100; focus: true
        font.family: font.name; font.pixelSize: 16; text: "hello"
    }
    TextEdit {
        id: edit; x: 60; y: 20
        font.family: font.name; font.pixelSize: 16; text: "hello\nworld"
    }
    function told(item, name) {
        const cursor = Qt.inputMethod.cursorRectangle, anchor = Qt.inputMethod.anchorRectangle;
        const caret = item.positionToRectangle(item.cursorPosition);
        console.log(name, Math.round(cursor.x - caret.x), Math.round(cursor.y - caret.y), Math.round(anchor.x), Math.round(anchor.y), cursor.x > anchor.x, cursor.width === anchor.width);
    }
    Timer {
        running: true; interval: 100
        onTriggered: {
            told(field, "caret at the end");
            field.select(0, 3);
            told(field, "selected");
            field.select(3, 0);
            told(field, "backwards");
            edit.forceActiveFocus();
            edit.select(0, 8);
            told(edit, "two lines");
            Qt.quit();
        }
    }
}
