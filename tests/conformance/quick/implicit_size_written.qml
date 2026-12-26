// A layout keeps a size written over its own until something in it changes.
import QtQuick
import QtQuick.Layouts
Item { id: r; width: 300; height: 300
 component Box: Rectangle { implicitWidth: 20; implicitHeight: 10 }
 ColumnLayout { objectName: "empty" } ColumnLayout { objectName: "one"; Box {} } RowLayout { objectName: "inv"; Box { visible: false } } Column { objectName: "col" } Column { objectName: "colone"; Box {} } Grid { objectName: "grid" } StackLayout { objectName: "stack" }
 StackLayout { id: st; objectName: "pages"; Box {} Box {} Box {} }
 function dump(w) { let s = []; for (const i of r.children) s.push(i.objectName + ":" + [i.width, i.height, i.implicitWidth, i.implicitHeight]); console.log(w, s.join(" | ")) }
 function pages(w) { console.log(w, st.currentIndex, [0, 1, 2].map(i => st.children[i].visible + "/" + st.children[i].StackLayout.isCurrentItem), st.width, st.height) }
 property int n: 0
 Timer { interval: 80; repeat: true; running: true; onTriggered: { r.n++
   const s = r.n; if (s == 1) { dump("start"); for (const i of r.children) try { i.implicitHeight = 3 } catch (e) { console.log(i.objectName, e) } dump("set") } else if (s == 2) { dump("after"); for (const i of r.children) try { i.implicitWidth = 7 } catch (e) { console.log(i.objectName, e) } pages("pages"); st.children[0].visible = false; st.children[1].visible = true; pages("vis") } else if (s == 3) { dump("later"); pages("later"); st.width = 90 } else if (s == 4) { pages("resized"); st.currentIndex = 1; pages("1") } else if (s == 5) { pages("1 later"); st.children[2].visible = true; st.currentIndex = 0; pages("0") } else if (s == 6) { pages("0 later"); st.children[1].implicitHeight = 50 } else if (s == 7) { pages("hint"); st.children[0].visible = false; st.children[0].visible = true; pages("twice") } else if (s == 8) { pages("end"); Qt.quit() } } }
}
