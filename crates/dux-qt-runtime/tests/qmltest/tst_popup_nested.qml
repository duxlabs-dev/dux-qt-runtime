import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item { id: root; width: 300; height: 300
  Button { id: b; objectName: "b"; text: "b" }
  Popup { id: o; objectName: "o"; y: 50; width: 100; height: 100
    contentItem: Item { objectName: "oc"; Button { id: inner; objectName: "inner"; text: "i" } }
    Popup { id: k; objectName: "k"; x: 30; y: 30; width: 100; height: 100 } }
  component D: Dialog { width: 200; height: 150; standardButtons: Dialog.Ok | Dialog.Cancel }
  D { id: d1 } D { id: d2; focus: false } D { id: d3; modal: true; contentItem: TextField { objectName: "tf" } } D { id: d4; contentItem: TextField { focus: true; objectName: "tf" } }
  Dialog { id: d6; width: 200; height: 150; footer: DialogButtonBox { Button { text: "x"; objectName: "x" } } }
  Popup { id: d7; focus: true; contentItem: DialogButtonBox { standardButtons: Dialog.Yes | Dialog.No } }
  Dialog { id: d8; width: 200; height: 150; footer: Item { Button { objectName: "y" } } }
  TestCase { name: "N"; when: windowShown
   function label(i) { return (i.objectName.replace(/Popup|Dialog/, "") || i.text || "?") + (i.focus ? "+" : "") }
   function state(s) { console.log("=", s, o.visible, k.visible, k.opened, k.contentItem.visible, k.contentItem.parent.visible, k.Overlay.overlay ? k.Overlay.overlay.visible : "") }
   function test_a() { o.open(); k.open(); state("open"); o.close(); state("closed"); o.open(); state("again"); o.close(); k.close(); state("k") ; k.open(); state("k alone"); k.close()
     o.open(); k.parent = inner; k.open(); state("inner"); inner.visible = false; state("hidden"); inner.visible = true; state("shown"); root.visible = false; state("root"); root.visible = true; state("root back"); k.close(); o.close() }
   function test_b() { for (const d of [d1,d2,d3,d4,d6,d7,d8]) { b.forceActiveFocus(); d.open(); wait(20); console.log(label(root.Window.activeFocusItem)); keyClick(Qt.Key_Return); console.log(d.visible, d.result); keyClick(Qt.Key_Tab); console.log(label(root.Window.activeFocusItem)); keyClick(Qt.Key_Right);console.log(label(root.Window.activeFocusItem)); d.close(); wait(20); console.log(label(root.Window.activeFocusItem)) } }
 } }
