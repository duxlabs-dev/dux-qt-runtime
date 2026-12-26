import QtQuick
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material as M

Item {
    F.CheckBox { id: check; indicator: null }
    M.Slider { id: slider; handle: null }
    F.ComboBox { id: combo; indicator: null }
    M.RadioButton { id: radio; indicator: Rectangle { x: 4; implicitWidth: 17; implicitHeight: 8 } }
    F.ScrollBar { id: f; width: 10; height: 200; size: 0.01; position: 0.99 }
    M.ScrollBar { id: m; width: 15; height: 200; size: 0.01; position: 0.99 }
    F.BusyIndicator { id: fb }
    M.BusyIndicator { id: mb }

    Component.onCompleted: {
        console.log(check.indicator === null, combo.indicator === null, slider.handle === null)
        console.log(check.implicitIndicatorWidth, combo.implicitIndicatorWidth, slider.implicitHandleHeight)
        console.log(radio.indicator.x, radio.implicitIndicatorWidth, radio.implicitIndicatorHeight)
        for (let b of [f,m]) {
            console.log(b.minimumSize, b.visualSize, b.visualPosition)
            b.width = 20
            console.log(b.minimumSize, b.visualSize, b.visualPosition)
        }
        for (let b of [fb,mb])
            console.log(b.running, b.width, b.height, b.padding, b.contentItem.width)
        Qt.quit()
    }
}
