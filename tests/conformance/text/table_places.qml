import QtQuick

// Where each link of a table starts, found with linkAt.
Item {
    readonly property string words: "some words that go on"
    readonly property var texts: [
        '<table border=1><tr><td>[a]</td><td>[bb b]</td></tr><tr><td>[ccc]</td><td>[d]</td></tr></table>',
        '<table width=100%><tr><td>[a]</td><td>[bb b]</td><td>[c]</td></tr></table>',
        '<table width="100%"><tr><td width="50%">[a]</td><td>[b]</td><td>[c]</td></tr></table>',
        '<table width="100%"><tr><td>[b]</td><td>[c]</td><td width="50%">[a]</td></tr></table>',
        '<table width="100%"><tr><td width="80%">[a]</td><td width="80%">[b]</td></tr></table>',
        '<table><tr><td width=50>[a]</td><td>[' + words + ']</td></tr></table>',
        '<table width="100%"><tr><td width="10%">[' + words + ']</td><td>[' + words + ']</td></tr></table>',
        '<table><tr><td colspan=2>[' + words + ']</td><td>[x]</td></tr><tr><td>[a]</td><td>[bb]</td><td>[ccc]</td></tr></table>',
        '<table><tr><td>[some]</td><td>[b]</td></tr><tr><td colspan=2>[' + words + ']</td></tr></table>',
        '<table border=1><tr><td rowspan=2 valign=bottom>[a]</td><td>[x]<br>x</td><td valign=middle>[m]</td></tr><tr><td>[y]</td></tr></table>',
        '<table><tr valign=bottom><td>[a]</td><td>[b]<br>b</td></tr></table>',
        '<table cellpadding=5 border=2 cellspacing=3><tr><td align=right>[a]</td><td>[b]</td></tr><tr><td>[aaa]</td><th>[h]</th></tr></table>',
        '<table align=center><tr><td>[a]</td></tr></table>[after]',
        '<table align=right width="50%"><tr><td>[a]</td></tr></table>',
        '<table style="margin-top:7px;margin-bottom:9px;margin-left:5px"><tr><td>[c]</td></tr></table>[x]',
        '<table><tr><td style="padding:4px">[c]</td><td style="padding-left:9px">[d]</td></tr></table>',
        '<table border=1 style="border-collapse:collapse"><tr><td>[a]</td><td>[b]</td></tr><tr><td>[c]</td><td>[d]</td></tr></table>',
        '<table><tr><td>[a]<table border=1><tr><td>[in]</td><td>[on]</td></tr></table></td><td>[b]</td></tr></table>',
        '<center><table><tr><td>[a]</td></tr></table></center>',
        '<table><tr><td>[a]</td></tr><tr><td>[b]</td><td>[c]</td></tr></table>',
        '<table><tr><td><ul><li>[q]</li></ul></td><td>[p]</td></tr></table>',
        '<table><tr><td><h1>[a]</h1><p>[b]</p></td><td>[c]</td></tr></table>',
    ]
    function places(t) {
        const found = {};
        const h = Math.ceil(t.contentHeight), w = Math.ceil(t.contentWidth);
        for (let y = 0; y < h; y += 1) {
            for (let x = 0; x < w; x += 1) {
                const l = t.linkAt(x + 0.5, y + 0.5);
                if (l && !(l in found))
                    found[l] = x + " " + y;
            }
        }
        return Object.keys(found).map(k => k + ": " + found[k]).join(", ");
    }

    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: Text.RichText }
    T { id: free }
    T { id: narrow; width: 80; wrapMode: Text.Wrap }
    T { id: wide; width: 160; wrapMode: Text.Wrap }

    Component.onCompleted: {
        for (const s of texts) {
            let n = 0;
            const source = s.replace(/\[/g, () => `<a href="${n++}">`).replace(/\]/g, "</a>");
            console.log(s);
            for (const [name, t] of [["free", free], ["narrow", narrow], ["wide", wide]]) {
                t.text = source;
                console.log("  " + name, t.implicitWidth, t.contentWidth, t.contentHeight, places(t));
            }
        }
        Qt.quit();
    }
}
