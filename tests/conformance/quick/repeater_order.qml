import QtQuick
Window { visible: true
  function s(m) { let c = []; for (let k of v.children) c.push(k.objectName || "?"); console.log(m, c.join(" ")) }
  ListModel { id: m; ListElement { n: "a" } ListElement { n: "b" } }
  Item { id: v; Item { objectName: "first" } Repeater { objectName: "rep"; model: m; Item { required property string n; objectName: n } } Item { objectName: "last" } }
  Component.onCompleted: { s(0); m.insert(0, { n: "c" }); s(1); m.insert(1, { n: "d" }); s(2); m.append({ n: "e" }); s(3); m.move(0, 3, 1); s(4); m.move(3, 0, 1); s(5); Qt.quit() }
}
