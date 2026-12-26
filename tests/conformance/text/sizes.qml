import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: a
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "Hello, World! AVA fi"
    }

    Text {
        id: b
        font.family: "Google Sans Flex"
        font.pixelSize: 20
        font.weight: 700
        text: "Two\nlines here"
    }

    Text {
        id: c
        font.family: "DM Serif Display"
        font.pixelSize: 17
        text: "Serif gjpqy"
    }

    Text {
        id: d
        font.family: "Google Sans Flex"
        font.pixelSize: 13
    }

    Text {
        id: e
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "a\n"
    }

    Text {
        id: f
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "\n"
    }

    Text {
        id: g
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "a\n\nb"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("one line", a);
        size("two lines", b);
        size("serif", c);
        size("empty", d);
        size("newline last", e);
        size("only a newline", f);
        size("empty between", g);
        Qt.quit();
    }
}
