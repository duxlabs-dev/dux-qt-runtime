import QtQuick

// What is bold by itself stays so when the whole text was bold for a while, and is told from it then.
Item {
    id: root

    TextEdit { id: markdown; font.pixelSize: 13; textFormat: TextEdit.MarkdownText; text: "a **b** ~~d~~ _e_\n\n# f" }
    TextEdit { id: html; font.pixelSize: 13; textFormat: TextEdit.RichText; text: "a<b>b</b><span style='font-weight:400'>c</span>" }

    // Those that say nothing leave the text as it is around, and a line is taken away by "none" only.
    TextEdit {
        id: values
        font.pixelSize: 13; textFormat: TextEdit.RichText
        text: ["font-weight:bolder", "font-weight:x", "font-style:x", "font-family:", "text-decoration:underline", "text-decoration:x",
            "text-decoration:none"].map((s, i) => "<span style='" + s + "'>" + i + "</span>").join("") + "<u><span style='text-decoration:line-through'>7</span></u>"
    }
    function looks(edit) {
        let s = ""
        for (let i = 0; i < edit.length; i++) {
            edit.select(i, i + 1)
            const f = edit.cursorSelection.font
            s += " " + (f.bold ? "b" : "") + (f.italic ? "i" : "") + (f.underline ? "u" : "") + (f.strikeout ? "s" : "") + (f.family === edit.font.family ? "" : "?")
        }
        return s
    }
    function fragment(edit, from, to) { return edit.getFormattedText(from, to).replace(/[^]*<!--StartFragment-->|<!--EndFragment-->[^]*/g, "") }

    function bold(edit) {
        let s = ""
        for (let i = 0; i < edit.length; i++) { edit.select(i, i + 1); s += edit.cursorSelection.font.bold ? "B" : "." }
        return s
    }
    function say() { console.log(bold(markdown), markdown.getFormattedText(0, markdown.length).trim(), bold(html)) }

    Component.onCompleted: {
        say()
        for (const on of [true, false]) {
            for (const edit of [markdown, html]) edit.font.bold = edit.font.italic = edit.font.underline = edit.font.strikeout = on
            say()
            values.font.bold = values.font.italic = values.font.underline = values.font.strikeout = on
            console.log(looks(values))
            console.log(fragment(html, 0, 2), fragment(values, 7, 8))
        }
        markdown.append("g")
        console.log(markdown.text)
        Qt.quit()
    }
}
