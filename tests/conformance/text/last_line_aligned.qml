import QtQuick

// A text whose implicit height counts an empty last line stands in it as aligned, by the lines it shows.
Item {
    id: root
    component L: Text { width: 200; font.family: "Google Sans Flex"; font.pixelSize: 14; wrapMode: Text.Wrap; elide: Text.ElideRight; textFormat: Text.StyledText; verticalAlignment: Text.AlignVCenter; bottomPadding: 8
        function at() { for (let y = 0; y < 100; y++) if (linkAt(3, y)) return y; return -1 }
        function tell(n) { console.log(n, at(), height, contentHeight, lineCount, baselineOffset) } }
    property string later: ""
    L { id: a; text: "<a href='x'>abc</a><br>" }
    L { id: b; text: "<a href='x'>abc</a><br>"; verticalAlignment: Text.AlignTop }
    L { id: d; text: "<a href='x'>abc</a><br>"; verticalAlignment: Text.AlignBottom }
    Column { L { id: c; text: root.later; visible: text.length > 0 } }
    readonly property real read: c.implicitHeight
    L { id: e; height: 60; text: "<a href='x'>abc</a>" }
    function tell() { a.tell("a"); b.tell("b"); c.tell("c"); d.tell("d"); e.tell("e") }
    Component.onCompleted: { tell(); a.implicitHeight; b.implicitHeight; c.implicitHeight; d.implicitHeight; tell(); later = "<a href='x'>abc</a><br>"; tell(); c.implicitHeight; tell(); a.width = 100; b.width = 100; c.width = 100; tell(); a.text = "<a href='x'>abcd</a><br>"; tell(); Qt.quit() }
}
