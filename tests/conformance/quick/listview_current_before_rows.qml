import QtQuick
import "view_tales"
Tales {
 view: Component { ListView { property ListModel m: ListModel { } property string t; property string log; width: 100; height: 100; model: m; cacheBuffer: 0; delegate: Item { width: 100; height: 25 } highlightMoveDuration: 0
  onCurrentIndexChanged: log += " " + currentIndex; onCurrentItemChanged: log += currentItem ? " item" : " none"
  function fill(k) { for (let i = 0; i < k; i++) m.append({ n: i }) } function block(k) { let a = []; for (let i = 0; i < k; i++) a.push({ n: i }); m.append(a) } } }
 acts: ({ fill: (v, n) => v.fill(n), block: (v, n) => v.block(n), lay: v => v.forceLayout(), cur: (v, n) => { v.currentIndex = n }, first: (v, n) => v.m.insert(0, { n: 1 }), ins: (v, n) => v.m.insert(n, { n: 1 }), rem: (v, n) => v.m.remove(n), clear: v => v.m.clear(), wait: v => { }, reset: v => { const m = v.model; v.model = null; v.model = m } })
 tales: [ "=20,fill 30", "=20,block 30", "=20,block 10", "=20,block 10,block 15", "=20,block 10,lay,block 15", "=20,block 10,lay,block 11", "=2,fill 3", "=2,block 3", "=0,fill 3", "=-1,fill 3", "=-1,fill 3,lay,fill 2", "=3,wait,fill 5", "=3,wait,block 5", "=3,lay,fill 5",
  "cur 20,fill 30", "cur 20,block 30", "wait,cur 20,fill 30", "wait,cur 20,block 30", "wait,cur 2,fill 30", "lay,cur 20,fill 30", "cur 20,lay,fill 30", "cur 2,fill 5", "cur -1,fill 5", "wait,cur -1,fill 5", "fill 5", "wait,fill 5", "wait,fill 2,first 0",
  "fill 5,wait,cur 20,fill 3", "fill 5,wait,cur 20,block 30", "fill 5,wait,cur 7,ins 1,rem 0", "fill 5,wait,cur 7,rem 0,rem 0", "fill 5,wait,cur 7,first 0,wait,first 0,wait,first 0", "fill 5,wait,cur 3,clear,fill 5", "fill 5,wait,cur 3,clear,wait,fill 5", "fill 5,wait,cur 3,clear,wait,cur 2,fill 5", "fill 5,wait,cur 3,clear,cur 2,fill 5", "fill 5,wait,cur 3,clear,cur 2,wait,fill 5",
  "fill 5,wait,cur 3,first 0", "fill 5,wait,cur -1,first 0,wait,cur 9,first 0", "=3,fill 5,wait,reset", "=30,fill 5,wait,reset", "=30,fill 5,wait,cur 2,fill 1", "=4,fill 2,wait,fill 5", "=4,block 2,wait,block 5,wait,rem 0", "=1,ins 0,ins 0", "=1,ins 0,wait,ins 0,wait,ins 0" ]
}
