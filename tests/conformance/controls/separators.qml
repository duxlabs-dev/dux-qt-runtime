import QtQuick
import QtQuick.Controls.Basic
Item {
    ToolSeparator {id:s;orientation:Qt.Horizontal}
    PageIndicator {id:p}
    Tumbler {id:t;model:["a","b","c"]}
    Component.onCompleted:{
        console.log(s.implicitWidth,s.implicitHeight,s.leftPadding,s.topPadding,p.currentIndex,p.width,p.height,p.padding,p.spacing)
        console.log(t.count,t.currentIndex,t.wrap,t.currentItem!==null,t.flickDeceleration,t.padding,ToolTip.policy)
        Qt.quit()
    }
}
