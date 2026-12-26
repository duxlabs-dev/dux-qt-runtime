import QtQuick
import QtQuick.Controls.Basic
Column {
    component T: Text { text: "Agy\nB"; font.family: "Google Sans Flex"; font.pixelSize: 20 }
    T { id: a; font.preferTypoLineMetrics: true; onFontChanged: if (done) console.log("a", a.font) }
    T { id: b; font.contextFontMerging: true; onFontChanged: if (done) console.log("b", b.font) }
    T { id: c; font.family: "DM Serif Display"; font.preferTypoLineMetrics: true }
    TextInput { id: input; font: c.font }
    Pane { font.preferTypoLineMetrics: true; font.contextFontMerging: true; Label { id: label } }
    FontMetrics { id: m; font: c.font }
    property font own: Qt.font({ family: "Google Sans Flex", pixelSize: 9 })
    property bool heard: a.font.preferTypoLineMetrics
    onHeardChanged: if (done) console.log("heard", heard)
    property bool done
    Component.onCompleted: {
        for (const f of [a.font, b.font, c.font, input.font, own])
            console.log(f, f.preferTypoLineMetrics, f.contextFontMerging, f.preferShaping)
        console.log("inherited", label.font.preferTypoLineMetrics, label.font.contextFontMerging)
        console.log(a.implicitHeight, b.implicitHeight, c.implicitHeight, input.implicitHeight, m.height, m.leading)
        done = true
        a.font.preferTypoLineMetrics = false
        a.font.preferTypoLineMetrics = false
        b.font.preferTypoLineMetrics = 1
        b.font.preferShaping = false
        console.log("same", a.font == b.font)
        b.font.contextFontMerging = b.font.preferTypoLineMetrics = false
        b.font.preferShaping = true
        console.log("same", a.font == b.font)
        own.contextFontMerging = true
        console.log(own.contextFontMerging, JSON.stringify(own))
        // This reads only one of them.
        const made = Qt.font({ pixelSize: 9, preferTypoLineMetrics: true, contextFontMerging: true })
        console.log(made.preferTypoLineMetrics, made.contextFontMerging, Object.keys(made))
        try { own.preferTypoLineMetrics = "a"; console.log(own.preferTypoLineMetrics) } catch (e) { console.log(e) }
        try { own.preferTypoLineMetrics = undefined; console.log(own.preferTypoLineMetrics) } catch (e) { console.log(e) }
        Qt.quit()
    }
}
