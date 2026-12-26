// `undefined` written for properties that have a reset.
import QtQuick
import QtQuick.Controls.Basic
Item { id: top; width: 300; height: 300
 Rectangle { id: r; color: undefined } ComboBox { id: c; down: undefined; editText: undefined; editable: true; model: ["a", "b"] } Label { id: other } Button { id: b; font: undefined; locale: undefined; text: "x" }
 DialogButtonBox { id: d; alignment: undefined } Drawer { id: dr; dragMargin: undefined } Page { id: pg; title: undefined; header: Label { text: "h" } } Pane { id: pa; contentWidth: undefined; Item { implicitWidth: 33; implicitHeight: 22 } } Popup { id: po; margins: undefined; closePolicy: undefined } ScrollBar { id: s; interactive: undefined }
 Component.onCompleted: { console.log(r.color, c.down, c.editText, pg.title, pa.contentWidth, po.margins, po.closePolicy, s.interactive, dr.dragMargin, d.alignment, b.font.family === other.font.family, b.locale.name); Qt.quit() } }
