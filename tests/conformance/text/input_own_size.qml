import QtQuick
import QtQuick.Templates as T

Item {
    id: root

    // As controls do: the size is theirs, the text goes by its alignment.
    component Line: T.TextField {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "abc"
        padding: 6
        implicitWidth: 200
        implicitHeight: 40
    }
    component Page: T.TextArea {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "abc\nde"
        padding: 6
        implicitWidth: Math.max(contentWidth + 12, 90)
        implicitHeight: Math.max(contentHeight + 12, 80)
    }

    Line { id: a; verticalAlignment: TextInput.AlignVCenter }
    Line { id: b; verticalAlignment: TextInput.AlignBottom; horizontalAlignment: TextInput.AlignRight }
    Line { id: c; horizontalAlignment: TextInput.AlignHCenter; height: 60 }
    Page { id: d; verticalAlignment: TextEdit.AlignVCenter; horizontalAlignment: TextEdit.AlignRight }
    Page { id: e; verticalAlignment: TextEdit.AlignBottom; wrapMode: TextEdit.Wrap }

    function put(t) {
        const c = t.cursorRectangle;
        console.log(t.width.toFixed(1), t.height.toFixed(1), t.contentWidth.toFixed(1), c.x.toFixed(1), c.y.toFixed(1), t.baselineOffset.toFixed(1));
    }

    Component.onCompleted: {
        for (const t of [a, b, c, d, e])
            put(t);
        a.implicitHeight = 50;
        b.implicitWidth = 100;
        d.text = "a longer line\nand\nmore\nof\nthem\nhere";
        for (const t of [a, b, d])
            put(t);
        Qt.quit();
    }
}
