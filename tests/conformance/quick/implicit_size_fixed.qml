// Text, images, loaders and positioners alone say how large they would be.
import QtQuick
Item { id: r; Text { id: t; text: "a"; font.family: "Google Sans Flex" } Loader { id: l } Row { id: w }
 Component.onCompleted: { for (const s of ["Text { implicitWidth: 5 }", "Image { implicitHeight: 5 }", "Row { implicitWidth: r.width }", "Text { Component.onCompleted: implicitWidth = 4 }"]) try { Qt.createQmlObject("import QtQuick; " + s, r, "x") } catch (e) { console.log(e.message) }
  try { t.implicitWidth = 5 } catch (e) { console.log(e) } try { l.implicitWidth = 5 } catch (e) { console.log(e) } try { w["implicitHeight"] = 5 } catch (e) { console.log(e) } Qt.quit() } }
