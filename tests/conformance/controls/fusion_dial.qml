import QtQuick
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material as M

Item {
    F.Dial { id: f; value: 0.5 }
    M.Dial { id: m; value: 0.5 }
    function report(d) {
        const h = d.handle
        let p = h.mapToItem(d, 0, 0)
        console.log(d.width, d.height, d.padding, d.implicitBackgroundWidth, d.implicitBackgroundHeight)
        console.log(...[h.implicitWidth, h.width, h.height, h.x, h.y, p.x, p.y].map(n => Math.round(n * 100)))
    }
    Component.onCompleted: {
        for (let d of [f,m]) {
            report(d)
            d.width = 160
            d.height = 160
            report(d)
            d.value = 0.35
            d.width = 100
            report(d)
        }
        Qt.quit()
    }
}
