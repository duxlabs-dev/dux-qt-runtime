import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        wrapMode: Text.WordWrap
        maximumLineCount: 2
        text: "The quick brown fox jumps over the lazy dog"
    }

    Text {
        id: u
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        maximumLineCount: 1
        text: "a\nb\nc"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("two", t);
        size("one", u);
        u.elide = Text.ElideRight;
        size("one, elided", u);
        u.width = 50;
        size("one, elided, width", u);
        t.maximumLineCount = 0;
        console.log(t.maximumLineCount);
        size("zero", t);
        t.maximumLineCount = undefined;
        console.log(t.maximumLineCount);
        size("reset", t);
        Qt.quit();
    }
}
