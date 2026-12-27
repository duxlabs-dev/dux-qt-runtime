import QtQuick

// What run.py has both runtimes do. `make` builds a case with texts that no round had before, `step` changes it.
Item {
    id: root
    width: 1400
    height: 1000
    property int round
    property string what
    property string long
    readonly property var words: ("time person year way day thing man world life hand part child eye woman place work week"
        + " case point government company number group problem fact be have do say get make go know take see come think"
        + " look want give use find tell ask seem feel try leave call good new first last long great little own other old"
        + " right big high different small large next early young important few public bad same able").split(" ")

    FontLoader { id: sans; source: Qt.resolvedUrl("fonts/google-sans-flex/GoogleSansFlex.ttf") }

    function word(i) { return words[(i * 7919 + round * 31) % words.length] }
    function label(i) { return word(i) + " " + word(i + 1) + " " + (round * 1000 + i) }
    function prose(bytes, markdown) {
        const out = []
        let n = 0
        for (let p = 0; n < bytes; ++p) {
            // No two paragraphs are alike, or a cache would hide what they cost.
            const part = ["" + (round * 100000 + p)]
            for (let w = 0; w < 60 + p % 50; ++w) {
                const at = word(n + w * 3)
                part.push(markdown && w % 17 === 5 ? "**" + at + "**" : markdown && w % 23 === 7 ? "*" + at + "*" : at)
            }
            let text = part.join(" ")
            if (markdown && p % 8 === 0)
                text = "## " + part.slice(0, 5).join(" ") + "\n\n" + text
            else if (markdown && p % 8 === 3)
                text = "- " + part.slice(0, 20).join(" ") + "\n- " + part.slice(20).join(" ")
            out.push(text)
            n += text.length + 1
        }
        return out.join(markdown ? "\n\n" : "\n")
    }
    // The texts themselves are made here, and count for no case.
    function prepare(what, round) {
        root.round = round
        long = what === "plain" ? prose(50000, false) : what === "markdown" ? prose(50000, true)
            : what === "typing" ? prose(1000000, false) : ""
        root.what = what
    }
    function make() {
        const all = {
            items: items, labels: labels, elided: elided, plain: plain, markdown: markdown, typing: typing, list: list
        }
        loader.sourceComponent = all[what]
    }
    function clear() { loader.sourceComponent = null }
    function step(i) {
        if (what === "typing")
            loader.item.children[0].insert(500000 + i, "x")
        else
            loader.item.contentY = i % 400 * (what === "list" ? 30 : 3)
    }

    Loader { id: loader; anchors.fill: parent }

    component Cells: Flickable {
        id: cells
        property Component of
        contentHeight: 3000
        Repeater { model: 1000; delegate: cells.of }
    }
    Component { id: items; Cells { of: Item { required property int index; x: index % 10 * 140; y: Math.floor(index / 10) * 10; width: 130; height: 10 } } }
    Component { id: labels; Cells { of: Text { required property int index; x: index % 10 * 140; y: Math.floor(index / 10) * 10; font.family: sans.name; font.pixelSize: 13; text: root.label(index) } } }
    Component { id: elided; Cells { of: Text { required property int index; x: index % 10 * 140; y: Math.floor(index / 10) * 10; width: 70; elide: Text.ElideRight; font.family: sans.name; font.pixelSize: 13; text: root.label(index) } } }
    Component {
        id: plain
        Flickable { contentHeight: 20000; Text { width: 700; wrapMode: Text.Wrap; font.family: sans.name; font.pixelSize: 13; textFormat: Text.PlainText; text: root.long } }
    }
    Component {
        id: markdown
        Flickable { contentHeight: 20000; Text { width: 700; wrapMode: Text.Wrap; font.family: sans.name; font.pixelSize: 13; textFormat: Text.MarkdownText; text: root.long } }
    }
    Component {
        id: typing
        Item { TextEdit { width: 1300; wrapMode: Text.Wrap; font.family: sans.name; font.pixelSize: 13; text: root.long; focus: true; Component.onCompleted: cursorPosition = 500000; y: -cursorRectangle.y + 400 } }
    }
    // As a launcher's results or a file manager's list: rows come and go.
    Component {
        id: list
        ListView {
            model: 3000
            delegate: Item {
                required property int index
                width: 700
                height: 38
                Text { width: 24; font.family: icons.name; font.pixelSize: 22; font.variableAxes: ({ FILL: 0, wght: 400 }); text: ["folder", "description", "image", "movie"][index % 4]; y: 8 }
                Text { x: 34; width: 380; elide: Text.ElideRight; font.family: sans.name; font.pixelSize: 14; text: root.label(index); y: 10 }
                Text { x: 420; width: 90; horizontalAlignment: Text.AlignRight; font.family: sans.name; font.pixelSize: 12; text: index % 900 + " KiB"; y: 11 }
                Text { x: 520; width: 170; elide: Text.ElideRight; font.family: sans.name; font.pixelSize: 12; text: "2026-12-" + (index % 28 + 1) + " " + index % 24 + ":30"; y: 11 }
            }
        }
    }
    FontLoader { id: icons; source: Qt.resolvedUrl("fonts/material-design-icons/variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf") }
}
