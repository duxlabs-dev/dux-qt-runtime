import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    component Sample: Text {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        textFormat: Text.StyledText
    }
    Sample { text: '<h1>Big</h1>' }
    Sample { text: '<h3>Head</h3>text' }
    Sample { text: '<p>one</p><p>two</p>' }
    Sample { text: 'a<p>b</p>c' }
    Sample { text: '<ul><li>one</li><li>two</li></ul>' }
    Sample { text: '<ol><li>one</li><li>two</li></ol>after' }
    Sample { text: 'a  b\n c' }
    Sample { text: '&lt;tag&gt; &amp; &quot;q&quot; &nbsp;x &copy;' }
    Sample { text: '<font color="red" size="+2">big</font> x' }
    Sample { text: '<u>u</u><s>s</s><strong>st</strong><em>em</em>' }
    Sample { text: 'a<br><br>b' }
    Sample { text: '<h1>A</h1><h2>B</h2><h4>D</h4><h5>E</h5><h6>F</h6>' }
    Sample { text: 'x<ul><li>a</li><ul><li>b</li></ul></ul>y' }
    Sample { text: '<a href="x">link</a>' }
    Sample { text: 'unclosed <b>bold' }
    Sample { text: 'a <!-- c --> b' }
    Sample { text: '<foo>x</foo>' }
    Sample { text: ' last' }

    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        for (let i = 0; i < children.length; i++)
            size(i, children[i]);
        Qt.quit();
    }
}
