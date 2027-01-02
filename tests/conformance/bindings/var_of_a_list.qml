import QtQuick
// Each read of a list is another one to a `var`, which so tells of it again, as a binding to a list that changed has to.
Item { id: r; property var v; property list<Item> own; property int told: 0; onVChanged: told++
 property var kids: p.children; property int count: kids.length; property int news: 0; onKidsChanged: news++
 property var bound: own; property int many: bound.length; property var other; onOtherChanged: if (v !== other) v = other; property int both: 0
 Item { id: p } Item { id: a } Item { id: b }
 function go(name, f) { const all = []; told = 0; for (let i = 0; i < 3; i++) { f(); all.push(told) } console.log(name, all.join(" ")) }
 Component.onCompleted: {
  go("data", () => v = p.data); go("twice", () => { v = p.data; v = p.data }); go("children", () => v = p.children); go("own", () => v = own); go("visible", () => v = p.visibleChildren)
  go("pushed", () => { v = p.data; p.data.push(a); v = p.data; p.data.pop(); v = p.data }); go("held", () => { const d = p.data; v = d; v = d }); go("itself", () => v = v)
  news = 0; a.parent = p; console.log(count, kids.length, news); b.parent = p; console.log(count, kids.length, news); a.parent = b.parent = r; console.log(count, kids.length, news)
  own.push(a); console.log(many, bound.length); own = [a, b]; console.log(many, bound.length); own = []; console.log(many, bound.length)
  Qt.quit()
 }
}
