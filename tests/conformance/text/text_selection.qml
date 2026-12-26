import QtQuick

Item {
    property bool done: false

    TextEdit { id: e; width: 400; font.pixelSize: 20; text: "hello big world\nsecond line here\nthird" }
    TextSelection {
        id: s
        onDocumentChanged: console.log("document")
        onTextChanged: if (listens) console.log("text")
        property bool listens: false
    }

    function show(n, o) {
        console.log(n, o.selectionStart, o.selectionEnd, JSON.stringify(o.text), "editor", e.cursorPosition, e.selectionStart, e.selectionEnd);
    }

    Component.onCompleted: {
        const c = e.cursorSelection;
        console.log(c.font.pixelSize, c.alignment, c.color);
        show("at first", c);
        e.select(2, 5);
        show("selected", c);
        c.selectionStart = 6;
        show("start past the end", c);
        c.selectionEnd = 9;
        show("end", c);
        c.text = "BIG";
        show("replaced", c);

        show("without a document", s);
        s.document = e.textDocument;
        console.log(s.document === e.textDocument);
        show("own", s);
        s.selectionEnd = 5;
        show("end", s);
        s.text = "HEY";
        show("replaced", s);
        console.log(JSON.stringify(e.text));

        const moves = ["NextCharacter", "NextWord", "EndOfWord", "EndOfLine", "NextBlock", "EndOfBlock", "End",
            "PreviousWord", "PreviousCharacter", "StartOfBlock", "PreviousBlock", "StartOfWord", "Start", "Down", "Up",
            "Right", "WordRight", "WordLeft", "Left", "StartOfLine", "NoMove", "NextCell"];
        for (const move of moves) {
            const all = s.moveSelectionEnd(TextSelection[move]);
            show(move + " " + all, s);
        }
        show(s.moveSelectionStart(TextSelection.NextWord, 3), s);
        show(s.moveSelectionEnd(TextSelection.NextCharacter, 100), s);
        e.insert(0, "12");
        show("moved along", s);
        e.remove(0, 20);
        show("partly removed", s);
        done = true;
    }
}
