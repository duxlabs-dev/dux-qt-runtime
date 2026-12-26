import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    component Sample: Text {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: Text.MarkdownText
    }
    Sample { text: 'plain' }
    Sample { text: 'one **two** *three*' }
    Sample { text: 'one\n\ntwo' }
    Sample { text: '# Head\ntext' }
    Sample { text: '- one\n- two' }
    Sample { text: '1. one\n2. two' }
    Sample { text: 'one\ntwo' }
    Sample { text: '[link](http://x) after' }
    Sample { text: '> quote' }

    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        for (let i = 0; i < children.length; i++)
            size(i, children[i]);
        Qt.quit();
    }
}
