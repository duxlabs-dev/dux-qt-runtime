import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
Window { id: win; width: 400; height: 400; visible: true
 Pane { id: a; padding: 2; Column { id: ac; Rectangle { id: ar; width: 5; height: 7 } } }
 T.Pane { id: b; Item { id: bi; implicitWidth: 5; implicitHeight: 7 } }
 T.Pane { id: d; Item { id: di; width: 5; height: 7 } }
 Frame { id: e; padding: 0; Item { id: ei; implicitWidth: 5; implicitHeight: 7 } }
 Page { id: f; Item { id: fi; implicitWidth: 5; implicitHeight: 7 } header: Item { id: fh; implicitHeight: 3 } }
 function p(n) { console.log(n, [a, b, d, e, f].map(o => [o.implicitWidth, o.implicitHeight, o.contentWidth, o.contentHeight, o.implicitContentWidth, o.implicitContentHeight, o.contentItem.width].join(",")).join(" | ")) }
 Component { id: more; Item { implicitWidth: 60; implicitHeight: 60 } }
 property var m
 Timer { interval: 100; running: true; onTriggered: { p(0); ar.width = 50; bi.implicitWidth = 50; di.width = 50; ei.implicitHeight = 50; fi.implicitWidth = 50; p(1); t2.start() } }
 Timer { id: t2; interval: 100; onTriggered: { p(2); m = more.createObject(b.contentItem); p(3); bi.implicitWidth = 20; m.implicitWidth = 70; p(4); m.parent = null; p(5); bi.implicitWidth = 30; p(6); b.contentWidth = 9; bi.implicitWidth = 40; p(7); m.parent = b.contentItem; bi.parent = null; p(8); m.implicitWidth = 11; bi.implicitWidth = 12; p(9); fh.implicitHeight = 30; p(10); Qt.quit() } }
}
