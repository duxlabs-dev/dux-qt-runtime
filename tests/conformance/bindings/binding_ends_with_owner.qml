// A Binding that is destroyed gives back what it set, but not one that goes with the instance it is a part of.
import QtQuick
Item { id: root; width: 300; height: 300
  component W: Item { property string n; property string s: "old"; property real w: root.width - 100 }
  W { id: a1; n: "a1" }
  W { id: a2; n: "a2" }
  W { id: a3; n: "a3" }
  W { id: a4; n: "a4" }
  W { id: a5; n: "a5" }
  W { id: a6; n: "a6" }
  W { id: a7; n: "a7" }
  W { id: a8; n: "a8" }
  Component { id: c1; Binding { target: a1; property: "w"; value: 7 } }
  Component { id: c2; Binding { target: a2; property: "s"; value: "new" } }
  Component { id: c3; Item { Binding { target: a3; property: "w"; value: 7 } Binding { target: a3; property: "s"; value: "new" } } }
  Component { id: c4; Item { id: p; property var t: a4; Binding { target: p.t; property: "w"; value: 7 } Binding { target: p.t; property: "s"; value: "new" } } }
  Component { id: c5; Item { id: p; Binding { target: a5; property: "w"; value: 7; when: p.width == 0 } Binding { target: a5; property: "s"; value: "new"; when: p.width == 0 } } }
  Component { id: c6; Item { id: p; property real v: 7; property string s: "new"; Binding { target: a6; property: "w"; value: p.v } Binding { target: a6; property: "s"; value: p.s } } }
  Component { id: c7; Item { Item { Binding { target: a7; property: "w"; value: 7 } Binding { a7.s: "new" } } } }
  Component { id: c8; QtObject { property var b: Binding { target: a8; property: "w"; value: 7 } property var d: Binding { target: a8; property: "s"; value: "new" } } }
  property var all: [a1, a2, a3, a4, a5, a6, a7, a8]
  function say(t) { console.log(t, all.map(a => a.n + " " + a.w + " " + a.s).join(", ")) }
  property var made: []
  Component.onCompleted: { say("start"); for (const c of [c1, c2, c3, c4, c5, c6, c7, c8]) made.push(c.createObject(root)); say("made"); for (const m of made) m.destroy(); }
  Timer { interval: 30; running: true; onTriggered: { root.say("gone"); root.width = 400; root.say("wide"); Qt.quit() } }
}
