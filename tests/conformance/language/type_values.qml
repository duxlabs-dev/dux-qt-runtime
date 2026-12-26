import QtQuick
import QtQuick.Controls
import QtQuick.Layouts as L
import QtQml.Models
Item { id: root
 function t(n, f) { try { console.log(n, f()) } catch (e) { console.log(n, "!", e) } }
 component Mine: Item { enum E { A, B } }
 Item { id: o } QtObject { id: q }
 Component.onCompleted: {
  t(1, () => Item); t(2, () => Keys); t(3, () => L); t(4, () => L.Layout); t(6, () => Mine); t(7, () => Item === Item); t(8, () => Keys === Keys);   t(10, () => { Item.foo = 3; return Item.foo }); t(11, () => { Keys.foo = 3; return Keys.foo }); t(12, () => { Text.AlignRight = 9; return Text.AlignRight });
  t(13, () => o.Mine.B); t(14, () => o.Mine); t(15, () => typeof Item); t(16, () => typeof Keys); t(17, () => typeof L); t(18, () => JSON.stringify(Item)); t(19, () => JSON.stringify([L])); t(20, () => Object.keys(Item)); t(21, () => "" + Item + Keys);
  t(22, () => L.Layout.fillWidth); t(23, () => { L.Layout.fillWidth = true; return root.L.Layout.fillWidth }); t(24, () => o.L.Layout.fillWidth); t(25, () => ListView.view); t(26, () => ListView); t(27, () => Drag); t(29, () => Item.prototype); t(30, () => Item.toString()); t(31, () => Item.hasOwnProperty("x")); t(32, () => Overlay); t(33, () => Qt.isQtObject(Item)); t(34, () => o.Overlay.overlay === root.Overlay.overlay); t(35, () => String(Item.Center) + Item.Top); t(36, () => o.hasOwnProperty("Item")); t(37, () => o.Mine.E); t(38, () => o.Mine.E.B); t(39, () => o.Text.HAlignment.AlignRight); t(40, () => o.L.Rectangle); t(41, () => L.Nope); t(42, () => String(Item.nope));
   t(46, () => { L.foo = 1; return L.foo });
  t(50, () => o.Item); t(51, () => o.Keys); t(52, () => { o.Item.foo = 3; return o.Item.foo }); t(53, () => o.Text.AlignRight); t(54, () => o.Nope); t(55, () => o.Item === Item); t(56, () => o["Item"] + o?.Item?.y);
  t(57, () => ({}).Item); t(58, () => o.StandardKey.Copy); t(59, () => o.Item instanceof Object); t(60, () => q.Item);
  Qt.quit() }
}
