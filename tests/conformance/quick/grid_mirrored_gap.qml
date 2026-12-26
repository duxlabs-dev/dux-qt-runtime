import QtQuick
GridView {
    id: grid
    width: 320; height: 240
    LayoutMirroring.enabled: true
    cellWidth: 100; cellHeight: 60
    delegate: Item {
        required property int index
        width: grid.cellWidth - 10 - index
        height: grid.cellHeight - 8
    }
    model: 5
    function report() {
        forceLayout()
        let xy = []
        for (let i = 0; i < count; ++i) {
            let d = itemAtIndex(i)
            xy.push(d.x + "/" + d.y)
        }
        console.log(contentX,contentY,xy.join(" "))
    }
    Component.onCompleted: Qt.callLater(() => {
        report()
        cellWidth = 98
        report()
        cellWidth = 100
        report()
        LayoutMirroring.enabled = false
        report()
        verticalLayoutDirection = GridView.BottomToTop
        report()
        flow = GridView.FlowTopToBottom
        LayoutMirroring.enabled = true
        report()
        cellHeight = 58
        report()
        Qt.quit()
    })
}
