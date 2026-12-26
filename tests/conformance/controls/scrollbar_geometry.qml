import QtQuick
import QtQuick.Controls.Basic
Item {
 ScrollBar { id:b; width: 12; height: 100; size: 0.25 }
 function report(){console.log(b.size,b.position,b.minimumSize,b.visualPosition,b.visualSize,b.visible,b.contentItem.x,b.contentItem.y,b.contentItem.width,b.contentItem.height)}
 Component.onCompleted: {
    report()
    b.position = 0.9
    report()
    b.size = 0.3
    report()
    b.size = -1
    report()
    b.position=1.2
    report()
    b.minimumSize=0.5
    report()
    b.policy=ScrollBar.AlwaysOff
    report()
    Qt.quit()
 }
}
