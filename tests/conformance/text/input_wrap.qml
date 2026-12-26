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
        wrapMode: TextInput.WordWrap
        text: "The quick brown fox jumps over the lazy dog"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        put("words", t);
        for (const p of [4, 15, 16, 17, 30, 31, 43]) {
            t.cursorPosition = p;
            put("words", t);
        }
        [0, 15, 16, 43].forEach(p => {
            const b = t.positionToRectangle(p);
            console.log(p, r(b.x), r(b.y), r(b.width), r(b.height));
        });
        [[0, 0], [50, 5], [99, 5], [50, 25], [200, 25], [-5, 45], [50, 200], [50, -20]].forEach(p => console.log(p, t.positionAt(p[0], p[1])));
        t.wrapMode = TextInput.WrapAnywhere;
        put("anywhere", t);
        t.width = 60;
        put("narrower", t);
        t.text = t.text + " ";
        put("a space", t);
        t.width = undefined;
        put("no width", t);
        Qt.quit();
    }
}
