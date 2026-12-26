import QtQuick

// Formatted text that is edited.
Rectangle {
    width: 440
    height: 330

    component E: TextEdit {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: TextEdit.RichText
        baseUrl: Qt.resolvedUrl("../conformance/text/")
    }

    Grid {
        x: 5; y: 5
        columns: 3
        columnSpacing: 20
        rowSpacing: 12

        E { text: '<b>bold</b> <i>it</i> <u>under</u> <a href="x">link</a>' }
        E { text: '<h2>Head</h2><p>text</p>' }
        E { text: '<ul><li>one</li><li>two<ol><li>in</li></ol></li></ul>' }
        E { text: '<table border=1><tr><td>ab</td><td bgcolor=yellow>cd</td></tr><tr><td>e</td><td>f</td></tr></table>' }
        E { text: 'a <img src="images/red.png"> b' }
        E { text: '<p align=right>right</p><p>a longer line</p>' }
        E { textFormat: TextEdit.MarkdownText; text: '# H\n\nsome *words* and **more**\n\n- [x] a\n- [ ] b' }
        E { text: 'one <b>two</b> three<br>four'; selectionColor: "#80c0ff"; selectedTextColor: "black"; Component.onCompleted: select(2, 16) }
        E { text: '<span style="background-color:#ffd0a0; color:#a00000">marked</span> x<sup>2</sup> y<sub>1</sub>' }
        Text { font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: Text.MarkdownText; text: '- [x] a\n- [ ] b' }
    }
}
