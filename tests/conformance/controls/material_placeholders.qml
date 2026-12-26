import QtQuick
import QtQuick.Controls.Material as M
import QtQuick.Controls.Fusion as F

Item {
    F.TextField { id: f; font.pixelSize: 14 }
    M.TextField { id: m; font.pixelSize: 14 }
    F.TextArea { id: fa; font.pixelSize: 14 }
    M.TextArea { id: ma; font.pixelSize: 14 }
    Component.onCompleted: {
        for (let s of [f,m,fa,ma]) {
            const w = s.implicitWidth
            s.placeholderText = "Long placeholder text exceeding width"
            console.log(s.implicitWidth > w, s.implicitHeight)
            s.text = "Hi"
            console.log(s.implicitWidth > w, s.implicitHeight)
        }
        Qt.quit()
    }
}
