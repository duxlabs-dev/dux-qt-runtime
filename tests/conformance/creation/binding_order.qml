import QtQuick
Item { id: r; property int shared: 1
 property int p1: { console.log("p1"); return 1 }
 Item { objectName: { console.log("i1 name"); return "a" } property int o: { console.log("i1"); return 1 } Component.onCompleted: console.log("i1 complete") }
 Binding { property int own: { console.log("b1 own"); return 1 } value: { console.log("b1 value"); return 1 } Component.onCompleted: console.log("b1 complete") }
 Item { property int o: { console.log("i2"); return 1 } Component.onCompleted: console.log("i2 complete")
  Binding { property int own: { console.log("b2 own"); return 1 } value: { console.log("b2 value"); return 1 } Component.onCompleted: console.log("b2 complete") }
  Item { property int o: { console.log("i3"); return 1 } Component.onCompleted: console.log("i3 complete") } }
 QtObject { property int o: { console.log("q"); return 1 } Component.onCompleted: console.log("q complete") }
 Timer { property int o: { console.log("t"); return 1 } interval: { console.log("t int"); return 1 } Component.onCompleted: console.log("t complete") }
 Binding { property int own: { console.log("b3 own"); return 1 } when: { console.log("b3 when"); return true } value: { console.log("b3 value"); return 1 } property: { console.log("b3 prop"); return "x" } objectName: { console.log("b3 name"); return "x" } delayed: { console.log("b3 del"); return true } target: { console.log("b3 target"); return r } onOwnChanged: console.log("own ch"); onValueChanged: console.log("val ch") }
 property int p2: { console.log("p2"); return 1 }
 Component.onCompleted: { console.log("complete"); Qt.quit() }
}
