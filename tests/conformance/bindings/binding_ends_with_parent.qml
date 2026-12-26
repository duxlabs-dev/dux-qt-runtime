// A Binding that another instance owns gives back what it set when that one ends.
import QtQuick
import QtQml.Models
Item { id: root; width: 300; height: 300
  component W: Item { property string n; property string s: "old"; property real w: root.width - 100 }
  W { id: a1; n: "a1" }
  W { id: a2; n: "a2" }
  W { id: a3; n: "a3" }
  W { id: a4; n: "a4" }
  W { id: a5; n: "a5" }
  Component { id: b; Binding { required property var at; target: at; property: "w"; value: 7 } }
  Component { id: h; Item {} }
  Component { id: h3; Loader { sourceComponent: Binding { target: a3; property: "w"; value: 7 } } }
  Loader { id: l; sourceComponent: Binding { target: a4; property: "w"; value: 7 } }
  Instantiator { id: i; model: 1; Binding { target: a5; property: "w"; value: 7 } }
  property var all: [a1, a2, a3, a4, a5]
  function say(t) { console.log(t, all.map(a => a.n + " " + a.w).join(", ")) }
  property var one
  property var two
  property var three
  Component.onCompleted: { say("start"); one = h.createObject(root); b.createObject(one, {at: a1}); two = h.createObject(root); b.createObject(h.createObject(two), {at: a2}); three = h3.createObject(root); say("made");
    one.destroy(); two.destroy(); three.destroy(); l.active = false; i.model = 0; }
  Timer { interval: 30; running: true; onTriggered: { root.say("gone"); root.width = 400; root.say("wide"); Qt.quit() } }
}
