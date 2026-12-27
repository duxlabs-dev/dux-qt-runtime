// What is not given of a control's font comes from the nearest control around it, then from the window.
import QtQuick
import QtQuick.Controls.Basic as B
B.ApplicationWindow { id: r; width: 900; height: 300; visible: true; font.pixelSize: 25
 function f(x) { const n = x.font; return [n.pixelSize === Qt.application.font.pixelSize ? "app" : n.pixelSize, n.bold, n.italic, n.underline].join(" ") }
 B.Page { id: pg; font.bold: true
   B.Popup { id: p1; B.Button { id: b1 } Item { B.Label { id: l1 } } }
   B.Menu { id: m1; B.MenuItem { id: mi; text: "a" } }
   B.ComboBox { id: cb; model: 3; font.underline: true }
   B.SpinBox { id: sb; font.italic: true }
   B.ScrollView { id: sv; B.TextArea { id: ta } }
   header: B.ToolBar { id: tb; B.ToolButton { id: tb1 } }
   Item { id: plain; Item { B.Button { id: b2 } } }
   B.Dialog { id: dl; title: "x"; standardButtons: B.Dialog.Ok; font.italic: true; B.CheckBox { id: ck } }
 }
 B.Page { id: other; font.italic: true }
 footer: B.TabBar { id: tabs; B.TabButton { id: t1 } }
 menuBar: B.MenuBar { id: mb; B.Menu { title: "q" } }
 B.Button { id: whole; font: pg.font }
 B.Button { id: whole2; font: Qt.font({ pixelSize: 9 }) }
 B.Button { id: fam; font.bold: false; B.ToolTip { id: tt } }
 function all(w) { console.log("--", w); for (const [k, x] of Object.entries({p1,b1,l1,m1,mi,cb,sb,sv,ta,tb,tb1,b2,dl,ck,tabs,t1,mb,whole,whole2,fam,tt})) console.log(k, f(x)) }
 Timer { interval: 100; running: true; onTriggered: { all("start");
   
   plain.parent = other.contentItem; all("moved plain");
   b2.parent = other; console.log("b2 parent", f(b2)); b2.parent = r.contentItem; console.log("b2 parent", f(b2)); 
   r.font.pixelSize = 30; all("window 30"); pg.font.pixelSize = 11; all("page 11"); r.font.pixelSize = 31; all("window 31"); pg.font.bold = false; all("page unbold");
   cb.popup.open(); console.log(f(cb.popup));
   pg.font = Qt.font({ italic: true }); all("page font"); pg.font = r.font; all("page as window"); 
   plain.parent = null; b2.parent = plain; console.log("no window", f(b2)); plain.parent = pg.contentItem; console.log("into window", f(b2)); 
   const d = Qt.createQmlObject("import QtQuick; import QtQuick.Controls.Basic; Item { property alias b: q; Item { Button { id: q } } }", r); console.log("made", f(d.b)); d.parent = pg.contentItem; console.log("made in", f(d.b));
   Qt.quit() } } }
