import QtQuick
import QtQuick.Controls as T
Item { id: root; width: 400; height: 400; property real w: 0
 component Sl: T.Control { height: 40; contentItem: Row { width: parent.width; Item { width: parent.width; height: 36 } } }
 component Sm: T.Control { height: 40; implicitWidth: contentItem.implicitWidth; contentItem: Row { width: parent.width; Item { width: parent.width; height: 36 } } }
 Sl { id: a; width: root.w - 116 }
 Sl { id: b; width: -116 }
 Sm { id: c; width: root.w - 116 }
 Sm { id: d; width: -116 }
 Timer { interval: 100; running: true; onTriggered: { console.log(a.contentItem.implicitWidth, b.contentItem.implicitWidth, c.contentItem.implicitWidth, d.contentItem.implicitWidth); Qt.quit() } }
}
