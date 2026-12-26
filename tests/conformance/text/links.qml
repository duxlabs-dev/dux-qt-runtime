import QtQuick

Item {
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: Text.StyledText
        text: "one <a href=\"http://a\">two</a> three <a href=\"b\">four</a>"
        width: 60
        wrapMode: Text.WordWrap
    }


    Component.onCompleted: {
        for (let y = 5; y < t.height; y += 16)
            console.log([2, 12, 27, 40, 55, 70].map(x => "'" + t.linkAt(x, y) + "'").join(" "));
        console.log("'" + t.linkAt(5, -5) + "'");
        t.horizontalAlignment = Text.AlignRight;
        for (let y = 5; y < t.height; y += 16)
            console.log([2, 12, 27, 40, 55, 70].map(x => "'" + t.linkAt(x, y) + "'").join(" "));
        t.textFormat = Text.RichText;
        for (let y = 5; y < t.height; y += 16)
            console.log([2, 12, 27, 40, 55, 70].map(x => "'" + t.linkAt(x, y) + "'").join(" "));
        t.topPadding = 16;
        console.log("'" + t.linkAt(40, 5) + "'", "'" + t.linkAt(40, 21) + "'");
        t.textFormat = Text.PlainText;
        console.log("'" + t.linkAt(40, 21) + "'");
        Qt.quit();
    }
}
