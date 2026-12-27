// The fonts of the controls are those of the first style that is imported, here Basic.
import QtQuick
import QtQuick.Controls.Basic as B
import QtQuick.Controls.Material as M
import QtQuick.Controls.Fusion as F
Item { id: r; width: 400; height: 300
 function f(x) { const n = x.font; return [n.pixelSize === Qt.application.font.pixelSize ? "app" : n.pixelSize, n.weight, n.italic].join(" ") }
 B.Page { font.pixelSize: 30; B.Button { id: a; onFontChanged: console.log("a font", r.f(this)) } Item { B.Button { id: b; onFontChanged: console.log("b font", r.f(this)) } Item { B.Label { id: c } } } B.Popup { id: p; B.Button { id: pb } } }
 M.Page { id: mp; font.italic: true; M.Button { id: ma } M.TextField { id: mt } M.Label { id: ml } M.ItemDelegate { id: mi } M.ComboBox { id: mc } M.SpinBox { id: ms } M.TextArea { id: mta } M.TabButton { id: mtb } M.CheckBox { id: mck } M.GroupBox { id: mg } M.Switch { id: msw } M.Pane { id: mpa } M.ToolButton { id: mtl } M.RoundButton { id: mr } M.ToolBar { id: mto } M.Menu { id: mm; M.MenuItem { id: mmi } } M.Popup { id: mpp } M.Dialog { id: mdl } M.SearchField { id: mse } M.RadioDelegate { id: mrd } M.TabBar { id: mta1 } M.MenuBar { id: mbb } M.ToolTip { id: mtt } M.Tumbler { id: mtu } }
 F.Page { font.pixelSize: 17; F.Button { id: fa } F.Label { id: fl } F.TextField { id: ft } }
 Timer { interval: 100; running: true; onTriggered: { for (const [k, x] of Object.entries({a,b,c,p,pb,mp,ma,mt,ml,mi,mc,ms,mta,mtb,mck,mg,msw,mpa,mtl,mr,mto,mm,mmi,mpp,mdl,mse,mrd,mta1,mbb,mtt,mtu,fa,fl,ft})) console.log(k, f(x)); 
  mp.font.pixelSize = 40; for (const [k, x] of Object.entries({ma,mt,ml,mi,mc,mmi,mse})) console.log(k, f(x)); mp.font.pixelSize = undefined; console.log(f(mp)); Qt.quit() } } }
