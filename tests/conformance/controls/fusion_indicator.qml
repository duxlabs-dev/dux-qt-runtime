import QtQuick
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material as M

Item {
    F.ScrollIndicator { id: f; height: 100; size: 0.25; position: 0.3 }
    M.ScrollIndicator { id: m; height: 100; size: 0.25; position: 0.3 }
    F.CheckBox { id: c }
    M.Switch { id: s }
    F.Slider { id: fs }
    M.RangeSlider { id: ms }
    F.GroupBox { id: g; title: "Test"; width: 110; height: 80 }
    M.GroupBox { id: h; title: "Test"; width: 110; height: 80 }
    Component.onCompleted: {
        for (let b of [f,m]) {
            console.log(b.width, b.implicitHeight, b.padding, b.minimumSize, b.background === null)
            console.log(b.contentItem.width, b.contentItem.height, b.contentItem.y)
        }
        console.log(c.background === null, s.background === null, fs.contentItem === null, ms.contentItem === null)
        for (let b of [g,h])
            console.log(b.background.y, b.background.height, b.implicitBackgroundWidth)
        Qt.quit()
    }
}
