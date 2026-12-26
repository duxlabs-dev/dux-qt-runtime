import QtQuick
Item {
  component A: Rectangle { id: a; override property alias implicitWidth: i.width; final property alias implicitHeight: i.height; Item { id: i } }
  component C: Rectangle { id: a; property alias antialiasing: i.clip; Item { id: i } }
  component D: Rectangle { id: a; override property alias antialiasing: i.clip; Item { id: i } }
  component E: Item { override property alias own: e.clip; Item { id: e } }
  component F: Item { final property alias own: f.clip; Item { id: f } }
  component G: F { property int own: 3 }
  component H: Item { virtual property alias own: h.clip; Item { id: h } }
  A { } C { } D { } E { } F { } Loader { sourceComponent: G { Component.onCompleted: console.log("G", own) } } H { }
  Component.onCompleted: { console.log("done"); Qt.quit() } }
