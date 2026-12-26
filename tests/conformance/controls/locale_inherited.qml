// A control's locale: its own, that of the nearest control around it, the window's, the system's.
import QtQuick
import QtQuick.Controls.Basic
ApplicationWindow { id: w; width: 200; height: 200; visible: true; onLocaleChanged: console.log("w", locale.name)
 Pane { id: p; onLocaleChanged: console.log("p", locale.name)
  Item { id: mid; Button { id: b; onLocaleChanged: console.log("b", locale.name) } SpinBox { id: s; value: 1234; to: 9999; onLocaleChanged: console.log("s", locale.name, displayText); onDisplayTextChanged: console.log("s text", displayText) } }
  Button { id: own; locale: Qt.locale("fr_FR"); onLocaleChanged: console.log("own", locale.name) }
 }
 Popup { id: po; onLocaleChanged: console.log("po", locale.name); Button { id: pb; onLocaleChanged: console.log("pb", locale.name) } }
 Button { id: out; onLocaleChanged: console.log("out", locale.name) }
 Component.onCompleted: {
  const all = () => console.log([w, p, b, s, own, po, pb, out].map(o => o.locale.name).join(" "), s.displayText)
  all(); console.log("window"); w.locale = Qt.locale("de_DE"); all()
  console.log("pane"); p.locale = Qt.locale("ja_JP"); all()
  console.log("reset"); p.locale = undefined; all()
  console.log("same"); p.locale = Qt.locale("de_DE"); all()
  console.log("window 2"); w.locale = Qt.locale("en_US"); all()
  console.log("move"); out.parent = mid; all(); 
  console.log("own reset"); own.locale = undefined; all()
  console.log("popup"); po.locale = Qt.locale("it_IT"); all(); po.locale = undefined; all(); w.locale = undefined; all()
  console.log(out.locale.toString(12.5), s.textFromValue(1234, Qt.locale("de_DE")), s.valueFromText("1.234", Qt.locale("de_DE")))
  Qt.quit() }
}
