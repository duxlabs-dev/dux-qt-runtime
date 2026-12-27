import QtQuick
import QtQuick.Controls.Basic
Window {
 visible:true; width:200; height:100
 property var input: ["call start","wait 160","call change","wait 160","call hide","wait 220","call report"]
 Item {id:a;ToolTip.text:"one";ToolTip.delay:0}
 Item {id:b;ToolTip.text:"two";ToolTip.delay:0}
 function start(){console.log(a.ToolTip.toolTip===b.ToolTip.toolTip,a.ToolTip.toolTip.text);a.ToolTip.visible=true}
 function change(){report();b.ToolTip.show("custom")}
 function hide(){report();a.ToolTip.hide(); report();b.ToolTip.hide()}
 function report(){console.log(a.ToolTip.visible,b.ToolTip.visible,a.ToolTip.toolTip.text,b.ToolTip.text,a.ToolTip.toolTip.parent===b)}
}
