import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Text {
        id: t0
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        height: 51
        topPadding: 0
        verticalAlignment: Text.AlignTop
        text: "Aligned"
    }

    Text {
        id: t1
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        height: 51
        topPadding: 4
        verticalAlignment: Text.AlignVCenter
        text: "Aligned"
    }

    Text {
        id: t2
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        height: 51
        topPadding: 0
        verticalAlignment: Text.AlignBottom
        text: "Aligned"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("top", t0);
        size("center", t1);
        size("bottom", t2);
        t1.height = 10;
        size("center, low", t1);
        t2.height = 10;
        size("bottom, low", t2);
        t1.text = "";
        size("center, empty", t1);
        Qt.quit();
    }
}
