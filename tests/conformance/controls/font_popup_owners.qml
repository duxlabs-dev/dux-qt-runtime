// A popup has its font from the window, and the one of a combo box from that. Fonts show what was given to them only.
import QtQuick
import QtQuick.Controls.Basic as B
B.ApplicationWindow { id: r; width: 900; height: 300; visible: true; font.pixelSize: 25
 function f(x) { const n = x.font; return [n.pixelSize, n.bold, n.italic, n.underline].join(" ") }
 B.Pane { id: pn; font.bold: true; B.ComboBox { id: c1; model: 2; font.underline: true } B.ComboBox { id: c2; model: 2 } B.ComboBox { id: c3; model: 2; font.italic: true; popup: B.Popup { id: own; B.Label { id: ol } } } 
   B.Button { id: mbn; font.italic: true; B.Menu { id: mn } B.ToolTip { id: tt } } B.Menu { id: outer; font.italic: true; B.Menu { id: inner } }  }
 function all(w) { console.log("--", w); for (const x of [c1, c1.popup, c2, c2.popup, c3, own, ol, mn, tt, outer, inner]) console.log(f(x)) }
 Timer { interval: 100; running: true; onTriggered: { all("start"); c1.popup.open(); c2.popup.open(); own.open(); all("open"); c2.font.italic = true; c1.font.pixelSize = 40; pn.font.pixelSize = 8; all("set"); c1.popup.font.bold = true; c2.popup.close(); all("popup bold"); c1.font.pixelSize = 41; c2.font.underline = true; all("again"); c2.popup.open(); all("reopen");
   const d = Qt.createQmlObject("import QtQuick; Item { }", r); console.log(d.parent !== null, d.parent === r.contentItem); 
   const d2 = Qt.createQmlObject("import QtQuick; Window { }", r); console.log(d2.transientParent == r); 
   Qt.quit() } } }
