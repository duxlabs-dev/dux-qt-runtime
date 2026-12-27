import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

RowLayout {
    id: layout
    width: 400; height: 80; spacing: 0
    Button { id: a; implicitWidth: 50; implicitHeight: 30 }
    Button { id: b; implicitWidth: 50; implicitHeight: 30; Layout.useDefaultSizePolicy: Layout.SizePolicyImplicit }
    Slider { id: c; implicitWidth: 50; implicitHeight: 30; Layout.useDefaultSizePolicy: Layout.SizePolicyImplicit }
    Item { id: d; implicitWidth: 50; implicitHeight: 30; Layout.fillWidth: true }
    function report() {
        ensurePolished()
        console.log(a.Layout.useDefaultSizePolicy, b.Layout.useDefaultSizePolicy, c.Layout.fillWidth)
        console.log(layout.width, d.Layout.fillWidth, a.width, b.width, c.width, d.width, b.height, c.height)
        console.log(a.x,b.x,c.x,d.x,layout.Layout.minimumWidth,layout.Layout.maximumWidth)
    }
    Component.onCompleted: Qt.callLater(() => {
        report()
        c.Layout.fillWidth = false
        report()
        c.Layout.fillWidth = true
        report()
        Qt.quit()
    })
}
