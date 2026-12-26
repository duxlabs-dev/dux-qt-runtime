// macOS: cocoa
import QtQuick

Item {
    TextEdit {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        text: "abc"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        const show = () => console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment, r(t.positionToRectangle(0).x), r(t.positionToRectangle(3).x), r(t.implicitWidth), r(t.contentWidth));
        show();
        t.horizontalAlignment = TextEdit.AlignRight;
        show();
        t.horizontalAlignment = TextEdit.AlignHCenter;
        show();
        t.text = "\u05d0\u05d1\u05d2";
        show();
        t.horizontalAlignment = undefined;
        show();
        t.text = "abc";
        show();
        t.leftPadding = 10;
        t.rightPadding = 20;
        show();
        t.horizontalAlignment = TextEdit.AlignRight;
        show();
        Qt.quit();
    }
}
