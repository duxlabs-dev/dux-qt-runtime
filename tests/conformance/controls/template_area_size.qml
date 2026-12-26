import QtQuick
import QtQuick.Templates as T
Item {
    width: 300; height: 100
    T.TextArea { font.family: "Google Sans Flex"; id: a; font.pixelSize: 30; topPadding: 4 }
    T.TextArea { font.family: "Google Sans Flex"; font.pixelSize: 12; id: b; onImplicitHeightChanged: console.log("ih", implicitHeight); onImplicitWidthChanged: console.log("iw", implicitWidth) }
    T.TextArea { font.family: "Google Sans Flex"; font.pixelSize: 12; id: c; implicitWidth: contentWidth + 10; text: "abc" }
    Component.onCompleted: { console.log(a.implicitHeight, b.implicitHeight, c.implicitWidth, c.implicitHeight, a.contentHeight); a.text = "1\n2"; b.font.pixelSize = 40; b.text = "3\n3"; c.text = "abcdef"; console.log(a.implicitHeight, b.implicitHeight, c.implicitWidth.toFixed(1), c.implicitHeight, c.contentWidth.toFixed(1)); Qt.quit(); }
}
