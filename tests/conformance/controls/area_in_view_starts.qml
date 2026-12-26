import QtQuick
import QtQuick.Controls.Basic

// Where a view stands that a text area scrolls: at first past its start by the padding, then wherever the cursor is.
Item {
    id: r
    function s(n, f) {
        const a = f.TextArea.flickable;
        console.log(n, f.contentX, f.contentY, f.contentWidth, f.contentHeight, "|", a.width, a.height, "|", a.cursorRectangle);
    }
    component F: Flickable {
        TextArea.flickable: TextArea { font.family: "Google Sans Flex"; font.pixelSize: 14; wrapMode: TextArea.Wrap }
    }
    F { id: a }
    F { id: b; width: 10; height: 10 }
    F { id: d; width: 300; height: 200 }
    F { id: e; width: 300; height: 200; TextArea.flickable.text: "one\ntwo\nthree" }
    F { id: f; TextArea.flickable.text: "one\ntwo\nthree"; anchors.fill: parent }
    F { id: g; anchors.fill: parent }
    Item { width: 200; height: 200; F { id: h; anchors.fill: parent } }
    F { id: l; width: 40; height: 30; TextArea.flickable.wrapMode: TextArea.NoWrap; TextArea.flickable.text: "one two three four" }
    Component.onCompleted: {
        const all = { a, b, d, e, f, g, h };
        for (const k in all)
            s(k, all[k]);
        r.width = 300;
        r.height = 200;
        for (const k in all)
            s(k, all[k]);
        const x = l.TextArea.flickable;
        for (const p of [3, 5, 12, 18, 17, 10, 4, 1, 0]) {
            x.cursorPosition = p;
            s("l" + p, l);
        }
        Qt.quit();
    }
}
