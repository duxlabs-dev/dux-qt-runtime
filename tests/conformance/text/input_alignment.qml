// macOS: cocoa
import QtQuick

Item {
    TextInput {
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
        const edge = (p) => { t.cursorPosition = p; return r(t.cursorRectangle.x); };
        const show = () => console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment, edge(0), edge(3), r(t.implicitWidth), r(t.contentWidth));
        show();
        t.horizontalAlignment = TextInput.AlignRight;
        show();
        t.horizontalAlignment = TextInput.AlignHCenter;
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
        t.horizontalAlignment = TextInput.AlignRight;
        show();
        Qt.quit();
    }
}
