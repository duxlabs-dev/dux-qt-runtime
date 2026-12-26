import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t0
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        elide: Text.ElideNone
        text: "The quick brown fox jumps over the lazy dog"
    }

    Text {
        id: t1
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        elide: Text.ElideLeft
        text: "The quick brown fox jumps over the lazy dog"
    }

    Text {
        id: t2
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        elide: Text.ElideMiddle
        text: "The quick brown fox jumps over the lazy dog"
    }

    Text {
        id: t3
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        elide: Text.ElideRight
        text: "The quick brown fox jumps over the lazy dog"
    }

    Text {
        id: w
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        elide: Text.ElideRight
        wrapMode: Text.WordWrap
        text: "The quick brown fox jumps over the lazy dog"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("none", t0);
        size("left", t1);
        size("middle", t2);
        size("right", t3);
        t3.width = 400;
        size("right, room", t3);
        size("wrapped", w);
        w.height = 40;
        size("wrapped, height", w);
        w.height = 10;
        size("wrapped, low", w);
        w.maximumLineCount = 2;
        size("two lines, low", w);
        w.height = undefined;
        size("two lines", w);
        w.maximumLineCount = undefined;
        size("all", w);
        w.width = 0;
        size("no width", w);
        Qt.quit();
    }
}
