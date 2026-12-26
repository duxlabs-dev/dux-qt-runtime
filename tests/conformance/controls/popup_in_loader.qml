import QtQuick
import QtQuick.Controls
Window { id: w; visible: true; width: 300; height: 200
  component Base: Popup { parent: Overlay.overlay; width: parent?.width ?? 0; property alias t: c.text; contentItem: Text { id: c } }
  component Derived: Base { id: root; function show() { console.log("show", parent === w.Overlay.overlay, width); open() } }
  Loader { id: a; active: false; sourceComponent: Component { Derived { } } }
  Loader { id: b; active: false; sourceComponent: Component { Base { } } }
  Loader { id: c; active: false; sourceComponent: Popup { parent: Overlay.overlay } }
  Item { Loader { id: d; active: false; sourceComponent: Popup { parent: Overlay.overlay } } }
  Popup { id: e; parent: Overlay.overlay }
  Item { FocusScope { Popup { id: f; parent: Overlay.overlay } } }
  Timer { interval: 60; running: true; onTriggered: {
    a.active = true; console.log("a", a.item.parent === w.Overlay.overlay, a.item.width); a.item.show()
    b.active = true; console.log("b", b.item.parent === w.Overlay.overlay)
    c.active = true; console.log("c", c.item.parent === w.Overlay.overlay)
    d.active = true; console.log("d", d.item.parent === w.Overlay.overlay)
    e.open(); console.log("e", e.parent === w.Overlay.overlay, f.parent === w.Overlay.overlay)
    Qt.quit() } } }
