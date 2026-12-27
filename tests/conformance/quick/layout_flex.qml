import QtQuick
import QtQuick.Layouts
Item {
    FlexboxLayout {
        id:f; width:110; height:100
        Item {id:a;implicitWidth:40;implicitHeight:20}
        Item {id:b;implicitWidth:30;implicitHeight:10}
        Item {id:c;implicitWidth:50;implicitHeight:25}
    }
    function show(){
        f.ensurePolished()
        console.log(f.implicitWidth,f.implicitHeight,a.x,a.y,a.width,a.height,b.x,b.y,b.width,b.height,c.x,c.y,c.width,c.height)
    }
    Component.onCompleted:{
        console.log(f.direction,f.wrap,f.alignItems,f.alignContent,f.justifyContent,f.gap,f.rowGap,f.columnGap,a.FlexboxLayout.alignSelf)
        show()
        f.direction=FlexboxLayout.Row;f.wrap=FlexboxLayout.Wrap;f.gap=6;show()
        f.alignItems=FlexboxLayout.AlignCenter;f.justifyContent=FlexboxLayout.JustifySpaceBetween; show()
        f.direction=FlexboxLayout.RowReverse;show()
        Qt.quit()
    }
}
