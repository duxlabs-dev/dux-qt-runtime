import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item { id: root; width: 200; height: 200
 Item { id: a; objectName: "a"; activeFocusOnTab: true }
 SpinBox { id: s; objectName: "s" } SpinBox { id: t; objectName: "t"; editable: true } Label { id: l; text: "a" } TextField { id: f; objectName: "f" } Button { id: b; objectName: "b" } ComboBox { id: c; objectName: "c"; model: 3 } ComboBox { id: d; objectName: "d"; editable: true; model: 3 }
 TestCase { name: "T"; when: windowShown
  function n(o) { const s = []; while (o && s.length < 3) { s.push(o.objectName || "?"); o = o.parent } return s.join("<") }
  function test_a() { a.forceActiveFocus(); for (let i = 0; i < 9; ++i) { keyClick(Qt.Key_Tab); console.log(n(root.Window.activeFocusItem)) } console.log("back"); for (let i = 0; i < 9; ++i) { keyClick(Qt.Key_Tab, Qt.ShiftModifier); console.log(n(root.Window.activeFocusItem)) } } } }
