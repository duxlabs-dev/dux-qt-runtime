import QtQuick
import QtQuick.Templates as T
import QtQuick.Controls.Basic
Item {
 T.CheckBox {id:a}
 T.Button {id:b}
 T.AbstractButton {id:c}
 T.Control {id:d}
 T.ScrollBar {id:e}
 CheckBox {id:f}
 Button {id:g}
 ComboBox {id:h}
 Slider {id:i}
 SpinBox {id:j}
 ScrollBar {id:k}
 ToolButton {id:l}
 TabButton {id:m}
 Component.onCompleted:{
 for(let o of [a,b,c,d,e,f,g,h,i,j,k,l,m])
    console.log(o.focusPolicy,o.focusReason,o.activeFocusOnTab,o.hoverEnabled,o.wheelEnabled,o.padding,o.spacing,o.implicitWidth,o.implicitHeight,o.contentItem===null,o.background===null)
 console.log(a.indicator,a.tristate,a.checked,a.checkable,a.checkState,a.display,a.autoRepeatDelay,a.autoRepeatInterval)
 Qt.quit()
 }
}
