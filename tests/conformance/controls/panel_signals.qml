import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
Window {
    TextField { id:f }
    TextArea { id:a }
    Popup {id:p}
    DialogButtonBox {id:b}
    ScrollBar {id:s}
    FlexboxLayout {id:l}
    Component.onCompleted: {
        console.log(typeof f.implicitWidthChanged3,typeof a.implicitHeightChanged3)
        console.log(typeof p.windowChanged,typeof p.paletteCreated,typeof b.accept,typeof b.reject)
        console.log(typeof s.__decreaseVisual,typeof s.__increaseVisual,typeof l.countChanged)
        Qt.quit()
    }
}
