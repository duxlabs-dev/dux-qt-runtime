import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        lineHeight: 1.5
        text: "Hello\nsecond\nthird"
    }

    Text {
        id: u
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        lineHeight: 20
        lineHeightMode: Text.FixedHeight
        text: "Hello\nsecond\nthird"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("1.5", t);
        t.lineHeight = 0.8;
        size("0.8", t);
        t.lineHeight = 0;
        console.log(t.lineHeight);
        size("0", t);
        t.lineHeight = -1;
        console.log(t.lineHeight);
        size("20 px", u);
        u.lineHeight = 10;
        size("10 px", u);
        u.text = "one";
        size("10 px, one line", u);
        Qt.quit();
    }
}
