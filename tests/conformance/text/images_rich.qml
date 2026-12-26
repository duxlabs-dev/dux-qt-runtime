import QtQuick

Item {
    id: root
    function r(n) { return Number(n).toFixed(1); }
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount);
    }
    property int format: Text.RichText
    readonly property var texts: [
        'a <img src="images/red.png"> b',
        '<img src="images/red.png">',
        '<img src="images/red.png"/>',
        'a<img src="images/red.png">b',
        'a <img src="images/red.png" width="48"> b',
        'a <img src="images/red.png" height="40"> b',
        'a <img src="images/red.png" width="6" height="40"> b',
        'a <img src="images/red.png" width="12" height="4"> b',
        'a <img src="images/red.png" height="40" align="top"> b',
        'a <img src="images/red.png" height="40" align="middle"> b',
        'a <img src="images/red.png" height="40" align="bottom"> b',
        'a <img src="images/red.png" align="top"> b',
        'a <img src="images/red.png" align="middle"> b',
        'a <img src="images/red.png" height="13" align="middle"> b',
        'a <img src="images/red.png" height="40" align="middle"> b <img src="images/red.png" height="60"> c',
        'a <img src="images/red.png"><img src="images/red.png"> b',
        'a <img src="images/red.png"> <img src="images/red.png"> b',
        '<a href="x">a <img src="images/red.png"> b</a>',
        '<h1>a <img src="images/red.png"> b</h1>',
        'a <img width="30" height="30"> b',
        'a <img src="images/red.png" width="50%"> b',
        'a <img src="images/red.png" width=50> b',
        'a<br><img src="images/red.png" height="30"><br>b',
        '<img src="images/red.png" height="30" align="middle"><br><img src="images/red.png" height="30" align="top">',
    ]

    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 13; textFormat: root.format }
    T { id: t }
    T { id: narrow; width: 40; wrapMode: Text.WordWrap }
    T { id: tight; width: 40; elide: Text.ElideRight }
    T { id: big; font.pixelSize: 30 }

    Component.onCompleted: {
        for (const s of texts) {
            console.log(s);
            for (const [n, x] of [["  free", t], ["  narrow", narrow], ["  tight", tight], ["  big", big]]) {
                x.text = s;
                size(n, x);
            }
        }
        Qt.quit();
    }
}
