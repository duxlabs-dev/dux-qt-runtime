// A binding that reads what another still has to make, after what that one changes.
import QtQuick
import QtQuick.Window
Window {
    id: win
    visible: true; width: 300; height: 200
    Item {
        id: root
        property real pad: 4
        implicitWidth: Math.max(a.width, b.width) + pad * 2
        Item { id: a; x: (root.width - root.implicitWidth) / 2 + root.pad; width: 30; height: 5 }
        Item { id: b; x: a.x; width: 40; height: 5 }
    }
    Timer { interval: 100; running: true; onTriggered: { console.log(root.width, a.x, b.x); b.width = 60; console.log(root.width, a.x); Qt.quit() } }
}
