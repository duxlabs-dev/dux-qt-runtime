import QtQuick
import QtQuick.Templates as T
Item { width: 400; height: 400
 T.Control { id: a; width: 100; height: 40; contentItem: Item { implicitWidth: 10; implicitHeight: 10 } }
 T.Page { id: b; width: 100; height: 40; contentItem: Item { implicitWidth: 10; implicitHeight: 10 } header: Item { implicitHeight: 5 } }
 T.Control { id: d; width: 100; height: 40; contentItem: Item { } background: Item { implicitWidth: 5; implicitHeight: 10 } }
 T.Button { id: e; width: 100; height: 40; contentItem: Item { } indicator: Item { width: 5; height: 5 } }
 function p(n) { console.log(n, a.contentItem.width, a.contentItem.height, b.contentItem.width, b.contentItem.height, d.contentItem.width, d.contentItem.height, d.background.width, d.background.height, e.contentItem.width) }
 Timer { interval: 100; running: true; onTriggered: { p(0); for (const c of [a, b, d, e]) c.contentItem.width = 30; p(1); d.background.width = 20; p(2);
   a.contentItem.implicitWidth = 50; b.contentItem.implicitWidth = 40; b.contentItem.implicitHeight = 40; d.background.implicitWidth = 9; d.background.implicitHeight = 9; e.indicator.implicitWidth = 12; p(3); t2.start() } }
 Timer { id: t2; interval: 100; onTriggered: { p(4); b.header.implicitHeight = 9; p(5); a.leftPadding = 1; e.leftPadding = 2; d.leftInset = 2; p(6); for (const c of [a, b, d, e]) c.contentItem.width = 30; a.spacing = 5; e.spacing = 5; p(7); a.font.pixelSize = 40; b.contentWidth = 4; a.width = 101; b.width = 101; d.width = 101; p(8); Qt.quit() } }
}
