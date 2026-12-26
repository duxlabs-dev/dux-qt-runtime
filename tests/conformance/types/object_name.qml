// Whatever is an object has an objectName, and gives it first. Values have none.
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
Item { id: r; width: 10; height: 10; Layout.fillWidth: true; anchors.margins: 1; objectName: "r"
 ListModel { id: lm; ListElement { a: 1 } }
 function t(n, f) { let v; try { v = f() } catch (e) { v = String(e) } console.log(n, v) }
 function first(o) { const k = []; for (const x in o) { k.push(x); break } return k.join() }
 function all(n, o) { t(n, () => o.objectName === ""); t(n, () => { o.objectName = n; return o.objectName }); t(n, () => first(o)); t(n, () => typeof o.objectNameChanged) }
 Timer { interval: 20; running: true; onTriggered: { all("anchors", r.anchors); all("layout", r.Layout); all("row", lm.get(0)); all("screen", Screen); all("app", Qt.application); all("hints", Qt.styleHints);
   all("app2", Application); all("font", Qt.font({bold: true})); all("enter", r.Keys); all("layer", r.layer); all("drag", r.Drag); all("palette", r.palette); all("active", r.palette.active); all("tip", r.ToolTip); t("locale", () => Qt.locale().objectName); t("json", () => JSON.stringify(lm.get(0))); Qt.quit() } }
}
