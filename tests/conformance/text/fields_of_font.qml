import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        font.weight: 700
        font.letterSpacing: 2
        font.capitalization: Font.AllUppercase
        text: "Hello"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("spaced capitals", t);
        t.font.letterSpacing = 0;
        size("capitals", t);
        t.font.capitalization = Font.MixedCase;
        size("mixed", t);
        t.font.bold = false;
        size("medium", t);
        t.font.pixelSize = 0;
        console.log(t.font.pixelSize);
        t.font.features = { "tnum": 1 };
        t.text = "1111";
        size("tabular", t);
        t.font = Qt.font({ family: "DM Serif Display", pixelSize: 30 });
        size("other font", t);
        Qt.quit();
    }
}
