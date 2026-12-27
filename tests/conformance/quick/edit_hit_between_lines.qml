import QtQuick

// The border between two paragraphs belongs to the upper one, the one between two lines of a paragraph to the lower.
Item {
    component E: TextEdit { font.family: "Google Sans Flex"; font.pixelSize: 16; width: 60 }
    E { id: a; text: "aa\nbb\ncc" }
    E { id: b; text: "aaaaaa bbbbb ccccc"; wrapMode: Text.Wrap }
    E { id: c; text: "aa<br>bb<p>cc</p>dd"; textFormat: Text.RichText }
    E { id: d; text: "aa\nbbbbbb bbbbbb\n\ncc"; wrapMode: Text.Wrap; topPadding: 3 }
    TextInput { id: e; width: 60; font: a.font; text: "aaaaaa bbbbb ccccc"; wrapMode: Text.Wrap }
    function at(o) {
        const out = [], tops = [];
        for (let i = 0; i < o.length; i++) {
            const y = o.positionToRectangle(i).y;
            if (y != tops[tops.length - 1])
                tops.push(y);
        }
        for (const t of tops)
            for (const d of [-1, 0, 1])
                out.push(o.positionAt(3, t + d));
        return tops + " : " + out;
    }
    Component.onCompleted: {
        for (const o of [a, b, c, d, e])
            console.log(o.contentHeight, at(o));
        Qt.quit();
    }
}
