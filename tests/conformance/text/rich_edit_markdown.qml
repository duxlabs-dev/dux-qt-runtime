// What a TextEdit makes of Markdown, and how `text` writes it.
import QtQuick

Item {
    width: 300
    height: 200

    TextEdit { id: t; textFormat: TextEdit.MarkdownText; font.pixelSize: 16 }

    Component.onCompleted: {
        const f = "```"
        for (const source of [
            "plain",
            "two\nlines",
            "a\n\nb",
            "a  \nb",
            "# h1\n## h2\n### h3\n###### h6",
            "# a\ntext",
            "text\n# a",
            "- a\n- b\n\ntext",
            "* a\n* b",
            "+ a",
            "1. a\n2. b",
            "1) a",
            "3. a\n4. b",
            "- a\n  - b\n    - c\n- d",
            "- a\n\n  para",
            "- [ ] x\n- [x] y",
            "> q",
            "> q\n>\n> r",
            "a\n\n---\n\nb",
            f+"\ncode\n  more\n"+f+"\n\nafter",
            f+"rust\nlet a;\n"+f,
            "    ind\n    ind2",
            "*i* **b** ***bi*** ~~s~~ _u_ `c`",
            "**b *bi* b**",
            "[l](http://x)",
            "<http://x.y>",
            "http://x.y",
            "|a|b|\n|-|:-:|\n|c|d|",
            "x\n\n|a|b|c|\n|:-|:-:|-:|\n|long cell|d||\n\ny",
            "a \\* b \\_ c",
            "1\\. x",
            "a_b_c a*b",
            "\\# x",
            "a < b & c",
            "&lt;b&gt;",
            "a\\\\b",
            "\\- x",
            "\\+ x",
            "`a`b",
            "**b**c",
            "a**b**",
            "**b** ",
            "**a**\n\n**b**",
            "long words that go on and on and on and on for more than eighty columns because the writer of Qt wraps lines there and nobody knows why it does it",
            "- long words that go on and on and on and on for more than eighty columns because the writer of Qt wraps lines there and nobody knows",
            "> long words that go on and on and on and on for more than eighty columns because the writer of Qt wraps lines there and nobody",
            "<b>x</b> <u>u</u>",
            "a\u00a0b",
            "[x]",
            "a [x](y) (z)",
            "a | b",
            "- a\n\n1. b",
            "- a\n\n- b",
        ]) {
            t.text = source
            console.log(JSON.stringify(source), JSON.stringify(t.text), JSON.stringify(t.getText(0, 99)))
        }
        Qt.quit()
    }
}
