import QtQuick

Item {
    function put(name, t) {
        const c = t.cursorRectangle;
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), "|", r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), "|", t.cursorPosition, r(c.x), r(c.y), r(c.width), r(c.height));
    }
    TextInput {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        text: "The quick brown fox jumps over the lazy dog"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        put("start", t);
        for (const p of [0, 10, 14, 15, 20, 30, 43, 40, 35, 30, 28, 27, 20, 10, 5, 0]) {
            t.cursorPosition = p;
            put("at", t);
        }
        t.cursorPosition = 43;
        t.text = "The quick brown fox";
        put("shorter", t);
        t.cursorPosition = 0;
        t.cursorPosition = 19;
        t.width = 60;
        put("narrower", t);
        t.width = 200;
        put("wider", t);
        t.width = 60;
        t.horizontalAlignment = TextInput.AlignRight;
        t.cursorPosition = 0;
        put("right", t);
        t.cursorPosition = 10;
        put("right", t);
        t.horizontalAlignment = TextInput.AlignHCenter;
        put("center", t);
        t.cursorPosition = 19;
        put("center", t);
        t.rightPadding = 10;
        put("padded", t);
        t.autoScroll = false;
        put("no scroll", t);
        t.cursorPosition = 0;
        put("no scroll", t);
        t.cursorPosition = 19;
        put("no scroll", t);
        t.ensureVisible(19);
        put("ensured", t);
        t.ensureVisible(3);
        put("ensured", t);
        console.log(t.positionAt(0), t.positionAt(30));
        Qt.quit();
    }
}
