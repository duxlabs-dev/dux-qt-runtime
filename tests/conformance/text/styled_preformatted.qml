import QtQuick

// The spaces of preformatted text are kept, and no line breaks at them.
Item {
    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 20; textFormat: Text.StyledText }
    readonly property var texts: ["<pre>ab  cd   <br>xx</pre>", "<pre>ab  cd   \nxx</pre>", "<pre>ab\tcd</pre>", "<pre>  ab cd ef gh  </pre>", "x <pre>a  b</pre>  y", "ab     <br>xx"]
    Repeater { id: r; model: parent.texts; T { required property string modelData; text: modelData } }
    Repeater { id: r2; model: parent.texts; T { required property string modelData; text: modelData; width: 60; wrapMode: Text.WordWrap } }
    Component.onCompleted: {
        for (let i = 0; i < texts.length; i++) {
            const l = [JSON.stringify(texts[i])]
            for (const q of [r, r2]) { const t = q.itemAt(i); l.push(t.contentWidth === t.implicitWidth, t.lineCount) }
            console.log(l.join(" "))
        }
        const wide = s => { const t = r.itemAt(0); t.text = s; return t.implicitWidth }
        console.log(wide("<pre>ab  cd</pre>") > wide("<pre>ab cd</pre>"), wide("<pre>  ab</pre>") > wide("<pre>ab</pre>"))
        Qt.quit()
    }
}
