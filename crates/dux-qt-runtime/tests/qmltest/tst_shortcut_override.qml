import QtQuick
import QtQuick.Controls.Basic
import QtTest
FocusScope { id: root; width: 300; height: 300; property string log
  function say(s) { log += s + "; " }
  Item { id: x; Repeater { model: root.keys; Item { required property string modelData; Shortcut { sequence: modelData; onActivated: root.say("SHORTCUT") } } } }
  property var keys: []
  TextEdit { id: e; objectName: "e"; text: "one two" }
  TextInput { id: i; y: 50; text: "one two" }
  StackView { id: s; objectName: "s"; y: 100; width: 50; height: 50; initialItem: Item { objectName: "s1" } }
  StackView { id: s2; objectName: "s2"; y: 100; width: 50; height: 50; focus: true }
  Component { id: page; Item { objectName: "page" } }
  Component { id: fpage; Item { objectName: "fpage"; focus: true } }
  Keys.onPressed: ev => { if (ev.key < 0x1000020 || ev.key > 0x1000024) root.say("KEY") }
  TestCase { name: "E"; when: windowShown
   function test_shortcut() {
     const all = ["Ctrl+A","Ctrl+C","Ctrl+X","Ctrl+V","Ctrl+Z","Ctrl+Shift+Z","Ctrl+K","Ctrl+Backspace","Ctrl+Del","Shift+Del","Ctrl+Ins","Del","Backspace","Shift+Backspace","Left","Right","Up","Down","Shift+Left","Ctrl+Left","Ctrl+Right","Ctrl+Shift+Left","Home","End","Shift+Home","Ctrl+Home","Ctrl+End","Ctrl+Shift+End","PgUp","PgDown","Shift+PgUp","Return","Enter","Shift+Return","Ctrl+Return","Space","Shift+Space","Ctrl+Space","Tab","Escape","A","Shift+A","Alt+A","Meta+A","5","Ctrl+5","Ctrl+B","F3","Menu","Ctrl+Shift+A","Ctrl+Up","Ctrl+E"]
     for (const [n, o, ro] of [["edit", e, false], ["line", i, false], ["edit-ro", e, true], ["line-ro", i, true]]) { let taken = []
       for (const k of all) { root.keys = []; o.readOnly = ro; o.text = "one two three"; o.cursorPosition = 5; o.forceActiveFocus(); root.keys = [k]; wait(0); root.log = ""; keySequence(k); if (!root.log.includes("SHORTCUT")) taken.push(k + (root.log.includes("KEY") ? "(key)" : "")); }
       console.log(n, taken.join(" ")) } }
   function test_ends() { for (const o of [e, i]) for (const at of [0, 3]) { o.readOnly = false; o.text = "abc"; o.cursorPosition = at; o.forceActiveFocus(); const r = []; for (const [n, k, m] of [["L",Qt.Key_Left,0],["R",Qt.Key_Right,0],["U",Qt.Key_Up,0],["D",Qt.Key_Down,0],["H",Qt.Key_Home,0],["E",Qt.Key_End,0],["CL",Qt.Key_Left,Qt.ControlModifier],["CR",Qt.Key_Right,Qt.ControlModifier],["SL",Qt.Key_Left,Qt.ShiftModifier],["SR",Qt.Key_Right,Qt.ShiftModifier],["CH",Qt.Key_Home,Qt.ControlModifier],["CE",Qt.Key_End,Qt.ControlModifier],["B",Qt.Key_Backspace,0],["D",Qt.Key_Delete,0],["PU",Qt.Key_PageUp,0],["CZ",Qt.Key_Z,Qt.ControlModifier]]) { o.text = "abc"; o.cursorPosition = at; root.log = ""; keyClick(k, m); if (root.log.includes("KEY")) r.push(n) } console.log("goes on", o === e ? "edit" : "line", at, r.join(" ")) } }
   function f() { return root.Window.activeFocusItem.objectName }
   function test_stack() { s.forceActiveFocus(); console.log(f(), s.currentItem.focus); s.push(page, {}, StackView.Immediate); console.log(f(), s.currentItem.focus); s.push(fpage, {}, StackView.Immediate); console.log(f(), s.currentItem.focus); s.pop(StackView.Immediate); console.log(f(), s.currentItem.focus); s2.forceActiveFocus(); console.log(f()); s2.push(page, {}, StackView.Immediate); console.log(f(), s2.currentItem.focus); root.forceActiveFocus(); e.forceActiveFocus(); s2.push(page, {}, StackView.Immediate); console.log(f(), s2.currentItem.focus) ; s2.pop(StackView.Immediate); console.log(f(), s2.currentItem.focus) }
   Shortcut { sequence: "F5"; onActivated: root.say("BEHIND") }
   Popup { id: closes; width: 20; height: 20; Shortcut { sequence: "F6"; onActivated: root.say("INSIDE") } }
   Popup { id: stays; width: 20; height: 20; closePolicy: Popup.NoAutoClose }
   Popup { id: modal; width: 20; height: 20; modal: true; closePolicy: Popup.NoAutoClose }
   function test_behind() { for (const p of [closes, stays, modal]) { p.open(); wait(20); root.log = ""; keyClick(Qt.Key_F5); if (p === closes) keyClick(Qt.Key_F6); console.log(root.log); p.close(); wait(20); root.log = ""; keyClick(Qt.Key_F5); console.log(root.log) } }
 } }
