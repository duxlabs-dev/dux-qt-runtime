import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        padding: 4
        leftPadding: 10
        text: "Padded text"
    }

    Text {
        id: u
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        padding: 5
        width: 80
        wrapMode: Text.WordWrap
        elide: Text.ElideRight
        height: 40
        text: "Padded text that wraps at words"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("own left", t);
        console.log(t.padding, t.leftPadding, t.rightPadding, t.topPadding, t.bottomPadding);
        t.padding = 6;
        console.log(t.padding, t.leftPadding, t.rightPadding, t.topPadding, t.bottomPadding);
        size("6", t);
        t.leftPadding = undefined;
        console.log(t.leftPadding);
        t.padding = undefined;
        size("none", t);
        size("wrapped", u);
        u.bottomPadding = 0;
        size("wrapped, no bottom", u);
        Qt.quit();
    }
}
