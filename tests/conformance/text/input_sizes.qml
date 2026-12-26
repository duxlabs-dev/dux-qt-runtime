import QtQuick

Item {
    function put(name, t) {
        const c = t.cursorRectangle;
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), "|", r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), "|", t.cursorPosition, r(c.x), r(c.y), r(c.width), r(c.height));
    }
    TextInput {
        id: a
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "Hello, World! AVA fi"
    }

    TextInput {
        id: b
        font.family: "Google Sans Flex"
        font.pixelSize: 13
    }

    TextInput {
        id: c
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "a\nb"
    }

    TextInput {
        id: d
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "Trailing  "
    }

    TextInput {
        id: f
        font.family: "DM Serif Display"
        font.pixelSize: 17
        font.italic: true
        text: "Serif"
    }

    TextInput {
        id: g
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        padding: 4
        leftPadding: 10
        text: "Padded"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        [a, b, c, d, f, g].forEach((t, i) => {
            put(i, t);
            t.cursorPosition = 3;
            put(i, t);
            t.cursorPosition = t.length;
            put(i, t);
        });
        a.width = 50;
        put("narrow", a);
        a.height = 100;
        put("high", a);
        a.verticalAlignment = TextInput.AlignVCenter;
        put("centered", a);
        a.verticalAlignment = TextInput.AlignBottom;
        put("bottom", a);
        a.font.pixelSize = 20;
        put("large", a);
        g.text = "";
        put("empty, padded", g);
        Qt.quit();
    }
}
