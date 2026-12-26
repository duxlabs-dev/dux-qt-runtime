import QtQuick

// Italics of a font with an axis that leans it: Qt leans the upright shapes itself, unless a named instance does.
Item {
    id: root
    FontLoader { id: plain; source: "slanted_axis/Plain.ttf" }
    FontLoader { id: named; source: "slanted_axis/Named.ttf" }
    component T: Text {
        text: "Lean"
        font.pixelSize: 20
        function told() { console.log(font.family, font.italic, implicitWidth, advance.width, contentWidth) }
    }
    T { font.family: plain.name }
    T { font.family: plain.name; font.italic: true }
    T { font.family: plain.name; font.italic: true; font.bold: true }
    T { font.family: named.name }
    T { font.family: named.name; font.italic: true }
    T { font.family: "Google Sans Flex"; font.italic: true }
    T { font.family: "Google Sans Flex"; font.italic: true; width: 200; horizontalAlignment: Text.AlignRight }
    T { font.family: "Google Sans Flex"; font.italic: true; text: "Lean on\nme half" }
    T { font.family: "Google Sans Flex"; font.italic: true; text: "Lean on me "; width: 60; wrapMode: Text.Wrap }
    T { font.family: "Google Sans Flex"; font.italic: true; text: "on me "; width: 62; wrapMode: Text.Wrap }
    T { font.family: "Google Sans Flex"; text: "Lean on me half"; width: 60; elide: Text.ElideRight }
    T { font.family: "Google Sans Flex"; font.italic: true; text: "<b>Lean</b> half"; textFormat: Text.StyledText }
    TextMetrics { id: metrics; font.family: plain.name; font.pixelSize: 20; font.italic: true; text: "Lean" }
    Component.onCompleted: {
        for (const t of children) if (t.told) t.told();
        console.log(metrics.advanceWidth);
        Qt.quit();
    }
}
