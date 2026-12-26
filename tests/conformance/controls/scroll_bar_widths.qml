import QtQuick
import QtQuick.Controls
Item { id: root; width: 300; height: 200
  component T: Flickable { width: 50; height: 60; property alias t: t; ScrollBar.vertical: ScrollBar { id: t } }
  T { id: a }
  T { id: b; t.width: 6 }
  T { id: c; t.x: 5 }
  T { id: d; t.contentItem: Item {} }
  T { id: e; t.background: null }
  T { id: f; t.width: 0 }
  T { id: g; t.x: 5; t.width: 0 }
  Flickable { id: hf; width: 50; height: 60; ScrollBar.vertical: ScrollBar { id: h; contentItem: Item {} } }
  Flickable { id: jf; width: 50; height: 60; ScrollBar.vertical: ScrollBar { id: j; contentItem: Item {} background: null } }
  Flickable { id: kf; width: 50; height: 60; ScrollBar.vertical: ScrollBar { id: k; x: 5 } }
  Flickable { id: lf; width: 50; height: 60; ScrollBar.vertical: ScrollBar { id: l; width: 6; x: 5 } }
  Component.onCompleted: {
    const all = [a.t, b.t, c.t, d.t, e.t, f.t, g.t, h, j, k, l], fl = [a,b,c,d,e,f,g,hf,jf,kf,lf];
    const p = n => console.log(n, all.map(t => [t.x, t.width, t.height, t.implicitWidth].join()).join(" | "));
    p("start"); fl.forEach(x => x.width = 60); p("w"); fl.forEach(x => x.height = 70); p("h"); all.forEach(t => t.width = 7); p("tw"); fl.forEach(x => x.width = 80); p("w2"); fl.forEach(x => x.height = 90); p("h2"); all.forEach(t => t.x = 0); p("x0");  all.forEach(t => t.height = 3); p("h3");
    Qt.quit() }
}
