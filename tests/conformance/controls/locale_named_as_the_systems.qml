// A locale of the same name as the system's is another one, and putting it back is a change.
import QtQuick
import QtQuick.Controls.Basic
ApplicationWindow { id: w; visible: true; width: 90; height: 90
 property var log: []
 onLocaleChanged: log.push("window")
 Button { id: b; onLocaleChanged: w.log.push("button") }
 Component.onCompleted: {
  const name = locale.name, all = how => { console.log(how, log.join(" "), b.locale.name === name); log = [] }
  locale = Qt.locale(name); all("named")
  locale = Qt.locale(name); all("again")
  b.locale = Qt.locale(name); all("own")
  locale = undefined; all("system")
  b.locale = undefined; all("both")
  Qt.quit() }
}
