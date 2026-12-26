import QtQuick
import QtQuick.Controls.Basic
Item {
    DoubleSpinBox {id:d}
    RangeSlider {id:r;from:0;to:100;crossingEnabled:true}
    Component.onCompleted: {
        console.log(d.from,d.to,d.value,d.stepSize,d.decimals,d.displayText,d.editable,d.inputMethodHints)
        d.value=1.236;console.log(d.value,d.displayText);d.increase();console.log(d.value,d.displayText)
        r.setValues(80,20); console.log(r.first.value,r.second.value,r.handlesCrossed,r.effectiveFirstValue,r.effectiveSecondValue)
        r.crossingEnabled=false; console.log(r.first.value,r.second.value,r.handlesCrossed,r.effectiveFirstValue,r.effectiveSecondValue)
        console.log(Dial.Clockwise,Dial.CounterClockwise,ToolTip.Automatic,ToolTip.Manual,Popup.CloseMultiple,StackView.Transition)
        Qt.quit()
    }
}
