// insert(), remove(), append() and clear() of formatted text, with undo.
import QtQuick
import "scripts/Html.js" as Html

Item {
    width: 300
    height: 200

    TextEdit { id: t; textFormat: TextEdit.RichText; width: 300; font.pixelSize: 16 }

    readonly property string held: t.selectedText.length + t.selectedText.slice(0, 3)
    property int heard: 0
    Connections { target: t; function onSelectedTextChanged() { ++heard } }

    function show(what, short) {
        console.log("--", what, JSON.stringify(t.getText(0, 1000)), t.length, t.canUndo)
        if (!short)
            console.log(t.cursorPosition, Html.body(t.text))
    }
    function back() { t.undo(); t.cursorPosition = 0 }
    function ins(html, at, what) { t.text = html; t.insert(at, what); show(`${html} @${at} ${what}`); t.undo() }

    Component.onCompleted: {
        const tab = "x<table><tr><td>ab<td>cd<tr><td>ef<td>gh</table>yz";
        t.text = tab; show("tab");
        t.remove(3, 6); show("remove across cells"); back(); show("undo", true);
        t.remove(0, 3); show("remove into table"); back(); show("undo", true);
        t.remove(10, 15); show("remove out of table"); back();
        t.remove(1, 13); show("remove whole"); back(); show("undo", true);
        t.insert(3, "a\nb"); show("newline in cell"); back();
        t.remove(1,2); show("remove cell sep"); back();
        t.text = "<h1 align=center>one</h1><ul><li>a<li>b</ul>end"; show("H");
        t.remove(2,5); show("join blocks"); back();
        t.remove(0,4); show("join at start", true); back(); show("undo", true)
        t.remove(4,8); show("li gone"); back();
        t.insert(3, "\nq"); show("newline at h end"); back()
        t.insert(0, "q\n"); show("newline at h start"); back()
        t.insert(2, "<b>1</b>"); show("html 1"); back()
        t.insert(2, "<p align=right>1</p>"); show("html p"); back()
        t.insert(2, "<p align=right>1</p><p>2</p>"); show("html 2p"); back()
        t.insert(4, "<ul><li>1</ul>"); show("html li"); back()
        t.insert(3, "<table><tr><td>ab</table>"); show("html table"); back()
        t.insert(2, "a &amp; b"); show("amp"); back()
        t.append("<i>x</i>"); show("append"); back()
        t.append("plain"); show("append plain"); back()
        t.append("<h2>x</h2>"); show("append h2"); back()
        t.clear(); show("clear"); t.insert(0, "v"); show("clear, insert")
        t.text = ""; show("text empty"); t.append("k"); show("append to empty")
        t.text = "just <b>bold</b>"; t.insert(9, "v"); show("typing after bold"); t.insert(5, "w"); show("before bold")
        const c = "<p align=center>one</p><p align=right>two</p><ul><li>a</ul>"
        ins(c, 0, "new")
        ins(c, 4, "new")
        ins(c, 8, "new")
        ins(c, 4, "<p>new</p>")
        ins(c,4,"<p align=justify>1</p><p align=justify>2</p>")
        ins(c,7,"<p align=justify>1</p><p align=justify>2</p>")
        ins(c, 8, "<ul><li>n</ul>")
        ins(c, 0, "<ul><li>n</ul>")
        ins(c,9,"<ol><li>n<li>m</ol>")
        ins("<b>bold</b>", 2, "x")
        ins("<b>bold</b>", 2, " ")
        ins(c, 3, "a  b ")
        ins(c,3," b");
        ins("", 0, "<p align=right>n</p>")
        ins("", 0, "n")
        // A list and a rule start a block, but for a list at the start and in another.
        for (const at of [0, 2, 4]) ins("abcd", at, "<ul><li>n<li>m</ul>")
        ins("abcd", 4, "x<hr>")
        ins("", 0, "<hr>x")
        t.text = "ab"; t.append("<ul><li>n</ul>"); show("append li"); t.append("m"); show("and more")
        t.text = "ab"; t.append("<h1>n</h1>"); t.append(""); show("append nothing after a heading")
        ins("<table><tr><td><td>b</table>",1,"new")
        ins("<table><tr><td align=right>a<td>b</table>",1,"new")
        ins("<table><tr><td align=right>a<td>b</table>",3,"new")
        // Long selections, and one that gets short.
        t.text = "<p>" + "ab ".repeat(900) + "</p><p>" + "cd ".repeat(900) + "</p>"
        const length = t.length, told = () => console.log("selected", t.selectedText.length, t.selectedText.slice(-5), held, heard)
        t.select(0, length); told(); t.select(1, length); told(); t.select(1, length); told()
        t.insert(length, "xy"); told(); t.remove(5, 8); told()
        t.select(2, 4); told(); t.select(0, 5000); told(); t.deselect(); told()
        // What changes beside one is no news of it.
        t.select(0, 4500); told(); t.append("z"); told(); t.insert(5000, "z"); told(); t.insert(0, "z"); told(); t.insert(9, "z"); told()
        t.text = "<p>See [draft](notes)</p>"; t.textFormat = TextEdit.MarkdownText; console.log(t.getText(0, t.length))
        Qt.quit()
    }
}
