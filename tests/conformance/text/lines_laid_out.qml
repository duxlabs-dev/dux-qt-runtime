import QtQuick

Item {
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        wrapMode: Text.WordWrap
        text: "The quick brown fox jumps over the lazy dog"
        onLineLaidOut: line => console.log(line.number, r(line.x), r(line.y), r(line.width), r(line.height), r(line.implicitWidth), line.isLast)
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        console.log("narrower");
        t.width = 70;
        Qt.quit();
    }
}
