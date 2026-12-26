// What `textFormat` and fonts change in a text that is there.
import QtQuick
import "scripts/Html.js" as Html

Item {
    width: 300
    height: 200

    TextEdit { id: t; textFormat: TextEdit.RichText; width: 300; font.pixelSize: 16; color: "navy" }
    TextEdit { id: m; textFormat: TextEdit.MarkdownText; font.pixelSize: 16 }
    TextEdit {
        id: early
        text: "<b>early</b>"
        textFormat: TextEdit.RichText
        font.pixelSize: 16
        onTextChanged: console.log("early changed", length)
        Component.onCompleted: console.log("early completed", length, Html.body(text))
    }
    TextEdit { id: late; property string source: "a <i>b</i>"; text: source; textFormat: TextEdit.AutoText; onTextChanged: console.log("late changed", length) }

    function j(x) { return JSON.stringify(x) }

    Component.onCompleted: {
        t.text = "<p>a <font color=red>b</font></p>"
        t.color = "red"; t.font.bold = true
        console.log(Html.body(t.text))
        late.source = "plain"; console.log(late.text, late.length)
        late.source = "<u>x</u>"; console.log(Html.body(late.text), late.length)

        m.text = "a **b** c"; m.insert(1, "*i* q"); console.log(j(m.text))
        m.insert(0, "# h\n\n- x"); console.log(j(m.text))
        m.append("**z**"); console.log(j(m.text))
        m.select(0, 3); m.cursorSelection.font.bold = true; console.log(j(m.text))
        m.text = ""; console.log(j(m.text))
        m.textFormat = TextEdit.RichText; m.text = "<b>x</b> y"
        m.textFormat = TextEdit.MarkdownText; console.log(j(m.text))
        m.textFormat = TextEdit.PlainText; console.log(j(m.text))
        m.text = "<b>x</b> y"
        m.textFormat = TextEdit.AutoText; console.log(j(m.getText(0, 99)))
        m.textFormat = TextEdit.PlainText; console.log(j(Html.body(m.text)))
        Qt.quit()
    }
}
