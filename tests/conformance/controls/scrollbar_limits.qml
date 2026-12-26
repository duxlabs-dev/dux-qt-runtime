import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
Item {
 T.ScrollBar { id:a; width: 12; height: 100; size: 0.01 }
 ScrollBar { id:b; width: 12; height: 100; size: 0.01 }
 ScrollBar { id:c; width: 100; height: 12; orientation: Qt.Horizontal; size:0.3 }
 function report(o) {
     console.log(o.size,o.position,o.minimumSize,o.visualPosition,o.visualSize,o.stepSize,o.active,o.visible,o.interactive,o.orientation,o.policy)
 }
 Component.onCompleted: {
    for(let bar of [a,b,c]){
      report(bar)
      bar.position = 0.8
      report(bar)
      bar.increase()
      report(bar)
      bar.size = 1.2
      report(bar)
      bar.position = -0.5
      report(bar)
    }
    Qt.quit()
 }
}
