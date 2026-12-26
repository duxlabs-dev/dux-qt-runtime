import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: Math.min(implicitWidth, 120)
        elide: Text.ElideRight
        wrapMode: Text.WordWrap
        text: "The quick brown fox jumps over the lazy dog"
    }

    Text {
        id: u
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: Math.min(implicitWidth, 120)
        elide: Text.ElideRight
        text: "Short"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("long", t);
        size("short", u);
        u.text = "The quick brown fox jumps over";
        size("now long", u);
        t.text = "Short";
        size("now short", t);
        Qt.quit();
    }
}
