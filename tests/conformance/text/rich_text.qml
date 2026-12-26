import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    component Sample: Text {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: Text.RichText
    }
    Sample { text: 'plain' }
    Sample { text: 'one <b>two</b> three' }
    Sample { text: '<p>one</p><p>two</p>' }
    Sample { text: 'a<br/>b' }
    Sample { text: 'a<br/><br/>b' }
    Sample { text: '<h1>Big</h1>text' }
    Sample { text: '<h3>Head</h3>' }
    Sample { text: '<ul><li>one</li><li>two</li></ul>' }
    Sample { text: 'before<ul><li>one</li><li>two</li></ul>after' }
    Sample { text: '<ol><li>one</li></ol>' }
    Sample { text: '<a href="x" style="text-decoration:none; color:red;">link</a> after' }
    Sample { text: '<span style="font-size:20px">big</span> x' }
    Sample { text: '<div>a</div><div>b</div>' }
    Sample { text: '  a   b  ' }
    Sample { text: '<font size="5">x</font>' }
    Sample { text: '' }
    Sample { text: '<p></p>' }
    Sample { text: 'a<hr>b' }
    Sample { text: '<blockquote>q</blockquote>' }

    Text {
        id: w
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        width: 100
        wrapMode: Text.WordWrap
        textFormat: Text.RichText
        text: "The quick <b>brown fox</b> jumps over <a href=\"http://x\">the lazy</a> dog"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        for (let i = 0; i < children.length; i++)
            size(i, children[i]);
        w.maximumLineCount = 1;
        size("one line", w);
        w.elide = Text.ElideRight;
        size("elided", w);
        w.width = 50;
        size("narrow", w);
        Qt.quit();
    }
}
