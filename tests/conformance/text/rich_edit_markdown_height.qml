import QtQuick

// `Text` has room around the paragraphs of Markdown, `TextEdit` has none.
Item {
    id: root
    component E: TextEdit { font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: TextEdit.MarkdownText }

    E { text: "# H\n\nsome *words* and **more**\n\n- [x] a\n- [ ] b" }
    E { text: "some *words*\n\nmore" }
    E { text: "a\n\n---\n\nb\n\n> c\n>\n> d\n\n```\ne\n```" }
    E { text: "a\n\n|b|c|\n|-|-|\n|d|e|\n\nf" }
    E { text: "1. a\n\n   b\n2. c\n\nd"; font.pixelSize: 20 }
    // Its font is there only after the text.
    TextEdit { textFormat: TextEdit.MarkdownText; font.family: "Google Sans Flex"; font.pixelSize: 16; text: "abc\n\ndef" }
    Text { font: root.children[0].font; textFormat: Text.MarkdownText; text: "some *words*\n\nmore" }

    Component.onCompleted: {
        for (const c of root.children) {
            const at = c.positionToRectangle ? [0, 3, 5, 7].map(i => c.positionToRectangle(i).y) : ""
            console.log(c.implicitWidth, c.implicitHeight, at)
        }
        Qt.quit()
    }
}
