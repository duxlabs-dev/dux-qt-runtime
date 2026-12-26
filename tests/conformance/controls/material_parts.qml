import QtQuick
import QtQuick.Controls.Material

Control {
    font.family: "Google Sans Flex"
    CheckBox { id: check; width: 100; text: "On" }
    RadioButton { id: radio; width: 100; text: "On" }
    Switch { id: toggle; width: 100; text: "On" }
    ComboBox { id: combo; width: 160 }
    Slider { id: slider; width: 230; value: 0.35 }
    RangeSlider { id: range; width: 230; first.value: 0.25; second.value: 0.75 }
    ScrollBar { id: bar; height: 180; size: 0.45; position: 0.2; active: true }
    function part(p) {
        console.log(p.x, p.y, p.width, p.height, p.implicitWidth, p.implicitHeight)
    }
    Component.onCompleted: {
        for (let c of [check, radio, toggle, combo]) {
            part(c.indicator)
            console.log(c.implicitIndicatorWidth, c.implicitIndicatorHeight)
        }
        part(slider.background)
        part(slider.handle)
        part(range.first.handle)
        part(range.second.handle)
        slider.value = 0.8
        part(slider.handle)
        slider.orientation = Qt.Vertical
        slider.width = slider.implicitWidth
        part(slider.background)
        part(slider.handle)
        part(bar.contentItem)
        bar.height = 140
        part(bar.contentItem)
        Qt.quit()
    }
}
