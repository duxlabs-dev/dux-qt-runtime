import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: Text.StyledText
        text: "one <b>two</b> <i>three</i><br>four <font size=\"5\">five</font>"
    }

    Text {
        id: u
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "<b>auto</b>"
    }

    Text {
        id: v
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: Text.PlainText
        text: "<b>plain</b>"
    }

    Text {
        id: w
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "a < b and c > d"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("styled", t);
        size("auto", u);
        size("plain", v);
        size("not markup", w);
        u.text = "a &amp; b";
        size("only an entity", u);
        u.text = "a &amp; b<br/>c";
        size("entity and tag", u);
        Qt.quit();
    }
}
