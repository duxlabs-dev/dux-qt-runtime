import QtQuick
import QtQuick.Controls.Basic
Item {
 CheckBox { id:a; width:150; height:46 }
 RadioButton { id:b; width:150; height:46 }
 Switch { id:c; width:150; height:46 }
 CheckBox { id:d; width:150; height:46; text:"hello" }
 CheckBox { id:e; width:150; height:46; indicator: Item { implicitWidth:20;implicitHeight:24 } }
 Slider {id:s; width:180; height:50;value:0.5}
 ComboBox {id:f; width:180; height:50}
 Component.onCompleted: Qt.callLater(()=>{
    for(let o of [a,b,c,d,e,f])
        console.log(o.implicitIndicatorWidth,o.implicitIndicatorHeight,o.indicator?.width,o.indicator?.height,o.indicator?.x,o.indicator?.y,o.background===null)
    console.log(s.handle?.implicitWidth,s.handle?.implicitHeight,s.handle?.x,s.handle?.y,s.implicitHandleWidth,s.implicitHandleHeight,s.contentItem===null)
    Qt.quit()
 })
}
