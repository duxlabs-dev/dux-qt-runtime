import QtQuick
import QtQuick.Layouts
Item { id: r; width: 300; height: 300
 component Box: Item { implicitWidth: 20; implicitHeight: 10; Layout.alignment: Qt.AlignTop }
 component F: Box { Layout.fillWidth: true }
 component U: RowLayout { spacing: 2; uniformCellSizes: true }
 U { F { implicitWidth: 41 } F { } } U { F { implicitWidth: 41 } F { } F {} } U { F { implicitWidth: 41 } F { } Box { implicitWidth: 5 } } U { F { implicitWidth: 41 } Box { implicitWidth: 5 } } U { F { implicitWidth: 41 } F { Layout.minimumWidth: 7 } } U { F { implicitWidth: 41; Layout.maximumWidth: 50 } F { Layout.maximumWidth: 30 } } U { F { implicitWidth: 41 } Box { implicitWidth: 60 } Box { implicitWidth: 5 } }
 U { F { implicitWidth: 41; Layout.minimumWidth: 10 } F { Layout.minimumWidth: 7 } }  U { F { implicitWidth: 41; Layout.minimumWidth: 10 } F { Layout.minimumWidth: 7 } F { Layout.minimumWidth: 7 } Box { implicitWidth: 30 } }
 function dump(i, d) { let s = []; for (const c of i.children) s.push([c.x, c.y, c.width, c.height]); console.log(d, i.width, i.height, i.implicitWidth, i.implicitHeight, i.Layout.minimumWidth, i.Layout.maximumWidth, s.join(" | ")) }
 Timer { interval: 60; running: true; onTriggered: { let n = 0; for (const c of r.children) dump(c, n++); Qt.quit() } }
}
