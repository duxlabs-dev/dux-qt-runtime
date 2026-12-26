import QtQuick

Item {
    id: root
    function r(n) { return Number(n).toFixed(1); }
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount);
    }
    readonly property string words: "some words that go on for a while"
    readonly property var texts: [
        '<table><tr><td>a</td><td>bb b</td></tr><tr><td>ccc</td><td>d</td></tr></table>',
        '<table border=1><tr><td>a</td><td>' + words + '</td></tr></table>',
        '<table border=3 cellspacing=5 cellpadding=7><tr><td>a</td><td>' + words + '</td></tr></table>',
        '<table width=100%><tr><td>a</td><td>bb b</td></tr></table>',
        '<table width=300><tr><td width=50>a</td><td>bb b</td></tr></table>',
        '<table width="100%"><tr><td width="30%">a</td><td>' + words + '</td><td>c</td></tr></table>',
        '<table><tr><th>head</th><td align=right>b</td></tr><tr><td colspan=2>' + words + '</td></tr></table>',
        '<table border=1><tr><td rowspan=2 valign=middle>a<br>a<br>a</td><td>b<br>b</td></tr><tr><td>c</td></tr></table>',
        'x<table><tr><td>' + words + '</td><td>' + words + '</td></tr></table>y',
        '<p>before</p><table><tr><td><p>in p</p><p>two</p></td></tr></table><p>after</p>',
        '<table border=1 style="border-collapse:collapse"><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>',
        '<table><tr><td>a<table border=1><tr><td>in</td></tr></table></td><td>b</td></tr></table>',
        '<table height=90 align=center><tr><td>a</td></tr></table>',
        '<blockquote><table><tr><td>a</td></tr></table></blockquote>',
        '<ul><li><table><tr><td>a</td></tr></table></li></ul>',
    ]
    readonly property var marks: ['|a|b|\n|-|:-:|\n|1|2 2|\n', 'before\n\n|a|b|\n|-|-|\n|1|' + words + '|\n\nafter']

    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: Text.RichText }
    T { id: free }
    T { id: wrapped; width: 100; wrapMode: Text.WordWrap }
    T { id: anywhere; width: 60; wrapMode: Text.Wrap }
    T { id: whole; width: 100 }
    T { id: wide; width: 400; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignRight }

    Component.onCompleted: {
        for (const list of [texts, marks]) {
            for (const s of list) {
                console.log(s);
                for (const [n, x] of [["  free", free], ["  wrapped", wrapped], ["  anywhere", anywhere], ["  whole", whole], ["  wide", wide]]) {
                    x.textFormat = list === texts ? Text.RichText : Text.MarkdownText;
                    x.text = s;
                    size(n, x);
                }
            }
        }
        Qt.quit();
    }
}
