import QtQuick
import QtQuick.Controls.Basic
Item { id: top; width: 900; height: 400
 property var boxes: []
 Component { id: c; DialogButtonBox { width: 2400; font.family: "Google Sans Flex"; font.pixelSize: 12 } }
 function names(b, all) { let p=[]; for (let bit=10;bit<=27;++bit){const x=b.standardButton(1<<bit); if (x) p.push([Math.round(x.mapToItem(b,0,0).x),x.text,Math.round(x.width)])} p.sort((a,c)=>a[0]-c[0]); return all ? JSON.stringify(p) : p.map(x=>x[1]).join() }
 Component.onCompleted: {
  for (let l=0;l<5;l++) boxes.push(c.createObject(top,{buttonLayout:l,standardButtons:(0xffffc00 & ~DialogButtonBox.RestoreDefaults)}))
  for (const al of [0,1,2,4]) boxes.push(c.createObject(top,{buttonLayout:1,standardButtons:DialogButtonBox.Save|DialogButtonBox.Cancel|DialogButtonBox.Discard,width:500,alignment:al}))
  boxes.push(c.createObject(top,{buttonLayout:0,standardButtons:DialogButtonBox.Save|DialogButtonBox.Cancel|DialogButtonBox.Discard,width:200}))
  boxes.push(c.createObject(top,{buttonLayout:0,standardButtons:DialogButtonBox.Save|DialogButtonBox.Cancel|DialogButtonBox.Discard}))
  t.start()
 }
 Timer { id: t; interval: 100; onTriggered: { for (const b of top.boxes) console.log(b.buttonLayout, b.alignment, b.implicitWidth, b.implicitHeight, names(b, top.boxes.indexOf(b) > 4)); Qt.quit() } }
}
