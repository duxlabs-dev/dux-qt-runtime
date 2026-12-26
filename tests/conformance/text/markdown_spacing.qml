import QtQuick

Item {
    id: root
    property var made: []
    readonly property var texts: ["a\n\nb", "- a\n- b", "a  \nb", "# a\n\nb", "> a\n\n> b", "a\n\n---\n\nb", "```\na\nb\n```\nc", "p\n\n    a\n\nq", "1. a\n   - b\n\nc"]

    component Mark: Text {
        font.family: "Google Sans Flex"
        textFormat: Text.MarkdownText
    }
    Mark { id: pixels; font.pixelSize: 13 }
    Mark { id: points; font.pointSize: 12 }
    Mark { id: small; font.pointSize: 6 }
    Mark { id: given; font.pixelSize: 13; text: "a\n\nb" }
    Mark { id: givenPoints; font.pointSize: 18; text: "a\n\nb" }
    Mark { id: plain; font.pixelSize: 13; text: "a\n\nb"; textFormat: Text.PlainText }

    Component { id: fresh; Mark { font.pixelSize: 13 } }

    Component.onCompleted: {
        console.log("given", given.implicitHeight, givenPoints.implicitHeight);
        for (const t of texts) {
            pixels.text = points.text = small.text = t;
            const made = fresh.createObject(root, { text: t });
            console.log(JSON.stringify(t), pixels.implicitHeight, points.implicitHeight, small.implicitHeight, made.implicitHeight);
        }
        given.text = "c\n\nd";
        console.log("another text", given.implicitHeight);
        given.font.pixelSize = 20;
        console.log("another size", given.implicitHeight);
        given.textFormat = Text.PlainText;
        given.textFormat = Text.MarkdownText;
        console.log("again", given.implicitHeight);
        plain.textFormat = Text.MarkdownText;
        console.log("from plain", plain.implicitHeight);
        Qt.quit();
    }
}
