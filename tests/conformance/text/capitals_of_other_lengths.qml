import QtQuick

// The first letter takes more bytes as a capital, the second fewer.
Item {
    property bool done: false

    TextEdit { id: edit; text: "\u0250\u0131"; font.capitalization: Font.AllUppercase }
    Text { id: label; text: edit.text; font: edit.font; elide: Text.ElideRight }

    Component.onCompleted: {
        const places = new Set();
        for (let x = 0; x < edit.contentWidth + 10; x++)
            places.add(edit.positionAt(x, 1));
        console.log([...places]);

        let cut = 0;
        for (let width = 1; width < label.implicitWidth + 10; width++) {
            label.width = width;
            cut += label.truncated ? 1 : 0;
        }
        console.log(cut > 0, label.truncated);
        done = true;
    }
}
