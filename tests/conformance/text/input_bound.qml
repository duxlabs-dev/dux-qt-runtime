import QtQuick

Item {
    TextInput {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        anchors.fill: undefined
        width: Math.max(contentWidth, 40)
        text: "ab"
    }

    Rectangle {
        id: box
        width: t.implicitWidth + 10
        height: t.contentHeight + 4
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        console.log(r(t.width), r(box.width), r(box.height));
        t.text = "abcdefghijklm";
        console.log(r(t.width), r(box.width), r(box.height));
        t.insert(3, "XYZ");
        console.log(t.text, r(t.width), r(box.width), r(box.height));
        Qt.quit();
    }
}
