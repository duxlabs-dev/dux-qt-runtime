import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t0
        font.family: "Google Sans Flex"
        font.pixelSize: 40
        minimumPixelSize: 8
        width: 100
        height: 30
        fontSizeMode: Text.FixedSize
        text: "Fitted text"
    }

    Text {
        id: t1
        font.family: "Google Sans Flex"
        font.pixelSize: 40
        minimumPixelSize: 8
        width: 100
        height: 30
        fontSizeMode: Text.HorizontalFit
        text: "Fitted text"
    }

    Text {
        id: t2
        font.family: "Google Sans Flex"
        font.pixelSize: 40
        minimumPixelSize: 8
        width: 100
        height: 30
        fontSizeMode: Text.VerticalFit
        text: "Fitted text"
    }

    Text {
        id: t3
        font.family: "Google Sans Flex"
        font.pixelSize: 40
        minimumPixelSize: 8
        width: 100
        height: 30
        fontSizeMode: Text.Fit
        text: "Fitted text"
    }

    Text {
        id: w
        font.family: "Google Sans Flex"
        font.pixelSize: 40
        minimumPixelSize: 8
        width: 100
        height: 50
        wrapMode: Text.WordWrap
        fontSizeMode: Text.Fit
        text: "The quick brown fox jumps over the lazy dog"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        [t0, t1, t2, t3, w].forEach(t => {
            size("fitted", t);
            console.log(t.font.pixelSize, t.fontInfo.pixelSize);
        });
        t1.width = 20;
        size("too narrow", t1);
        console.log(t1.fontInfo.pixelSize);
        t1.width = 500;
        size("room", t1);
        console.log(t1.fontInfo.pixelSize);
        t1.elide = Text.ElideRight;
        t1.width = 20;
        size("too narrow, elided", t1);
        w.maximumLineCount = 1;
        size("one line", w);
        console.log(w.fontInfo.pixelSize);
        Qt.quit();
    }
}
