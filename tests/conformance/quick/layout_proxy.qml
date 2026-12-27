import QtQuick
import QtQuick.Layouts
Item {
    id: root
    Item {id: content; implicitWidth:20;implicitHeight:12;Layout.preferredWidth:48}
    LayoutItemProxy {id:a;target:content;width:100;height:60}
    LayoutItemProxy {id:b;target:content;width:200;height:160;visible:false}
    function show() {
        console.log(content.parent===a,content.parent===b,content.parent===root,content.visible,content.width,content.height,a.implicitWidth,a.implicitHeight,a.Layout.preferredWidth)
    }
    Component.onCompleted: {
        show();a.visible=false;show();b.visible=true;show();content.implicitWidth=44;show();Qt.quit()
    }
}
