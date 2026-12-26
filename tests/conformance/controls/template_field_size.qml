import QtQuick
import QtQuick.Templates as T
Item {
    id: root
    width: 300; height: 100
    T.TextField { font.family: "Google Sans Flex"; font.pixelSize: 12; id: a }
    T.TextField { font.family: "Google Sans Flex"; id: b; background: null; padding: 0; anchors.left: parent.left; anchors.right: parent.right; anchors.top: parent.top; anchors.bottom: parent.bottom; anchors.topMargin: 8; font.pixelSize: 14 }
    T.TextField { font.family: "Google Sans Flex"; font.pixelSize: 12; id: c; width: 100; height: 20; text: "x" }
    T.TextField { font.family: "Google Sans Flex"; font.pixelSize: 12; id: d; implicitWidth: 50; implicitHeight: contentHeight + topPadding + bottomPadding }
    Timer { running: true; interval: 40; onTriggered: { for (const o of [a, b, c, d]) console.log(o.implicitWidth, o.implicitHeight, o.width, o.height, o.contentWidth, o.contentHeight); a.text = "hello"; b.text = "hello"; for (const o of [a, b, c, d]) console.log(o.implicitWidth, o.implicitHeight, o.contentHeight); Qt.quit(); } }
}
