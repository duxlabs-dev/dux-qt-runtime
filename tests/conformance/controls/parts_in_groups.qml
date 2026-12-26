// Qt 6.8
import QtQuick
import QtQuick.Controls.Basic

Item {
    ComboBox { id: box; popup.height: 77; popup.objectName: "popup"; indicator.opacity: 0.2; popup.onVisibleChanged: console.log("visible", popup.visible) }
    Button { id: button; background.visible: false; contentItem.opacity: 0.5 }
    GroupBox { id: group; title: "t"; label.objectName: "label" }
    RangeSlider { id: range; first.handle.opacity: 0.3 }
    SpinBox { id: spin; up.indicator.opacity: 0.4 }
    ToolTip { id: tip; text: "x"; contentItem.opacity: 0.1; background.opacity: 0.2 }
    Component.onCompleted: {
        console.log(box.popup.height, box.popup.objectName, box.indicator.opacity)
        console.log(button.background.visible, button.contentItem.opacity)
        console.log(group.label.objectName, range.first.handle.opacity, range.second.handle.opacity)
        console.log(spin.up.indicator.opacity, tip.contentItem.opacity, tip.background.opacity)
        Qt.quit()
    }
}
