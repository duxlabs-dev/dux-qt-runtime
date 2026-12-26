import QtQuick
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material as M

Item {
    F.PageIndicator { id: f; count: 5; currentIndex: 2 }
    M.PageIndicator { id: m; count: 5; currentIndex: 2 }
    F.ToolSeparator { id: ft }
    M.ToolSeparator { id: mt }
    function report(o) {
        console.log(o.implicitWidth, o.implicitHeight, o.padding, o.horizontalPadding, o.verticalPadding, o.spacing)
    }
    Component.onCompleted: {
        report(f)
        report(m)
        for (let b of [ft, mt]) {
            report(b)
            b.orientation = Qt.Horizontal
            report(b)
        }
        Qt.quit()
    }
}
