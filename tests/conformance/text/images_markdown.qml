import QtQuick

Item {
    function r(n) { return Number(n).toFixed(1); }
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount);
    }
    Text { id: t; font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: Text.MarkdownText }
    Component.onCompleted: {
        for (const s of ['a ![x](images/red.png) b', '![x](images/red.png "title")', '- ![x](images/red.png)', 'a ![](images/red.png)', 'a\n\n![](images/red.png)\n\nb']) {
            t.text = s;
            size(JSON.stringify(s), t);
        }
        Qt.quit();
    }
}
