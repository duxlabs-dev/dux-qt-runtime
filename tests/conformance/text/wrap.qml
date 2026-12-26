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
        wrapMode: Text.NoWrap
        text: "The quick brown foxjumpsoverthelazydog and more"
    }

    Text {
        id: t1
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        wrapMode: Text.WordWrap
        text: "The quick brown foxjumpsoverthelazydog and more"
    }

    Text {
        id: t2
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        wrapMode: Text.WrapAnywhere
        text: "The quick brown foxjumpsoverthelazydog and more"
    }

    Text {
        id: t3
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        wrapMode: Text.Wrap
        text: "The quick brown foxjumpsoverthelazydog and more"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        size("no wrap", t0);
        size("words", t1);
        size("anywhere", t2);
        size("both", t3);
        t1.width = 60;
        size("words, narrower", t1);
        t1.width = undefined;
        size("words, no width", t1);
        t1.width = 0;
        size("words, zero", t1);
        Qt.quit();
    }
}
