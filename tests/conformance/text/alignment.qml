import QtQuick

Item {
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        text: "abc"
    }


    Component.onCompleted: {
        console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment);
        t.text = "\u05d0\u05d1\u05d2";
        console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment);
        t.horizontalAlignment = Text.AlignLeft;
        console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment);
        t.horizontalAlignment = undefined;
        console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment);
        t.text = "abc";
        console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment);
        t.horizontalAlignment = Text.AlignRight;
        console.log(t.horizontalAlignment, t.effectiveHorizontalAlignment);
        Qt.quit();
    }
}
