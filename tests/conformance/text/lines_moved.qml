import QtQuick

Item {
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 200
        wrapMode: Text.WordWrap
        text: "The quick brown fox jumps over the lazy dog"
        onLineLaidOut: line => {
            if (line.number === 0)
                line.width = 60;
            else
                line.x = 20;
        }
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        console.log(r(t.contentWidth), t.lineCount);
        Qt.quit();
    }
}
