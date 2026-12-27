import QtQuick

Item {
    id: outer
    Item {
        id: row
        readonly property int band: lead.visible ? 20 : 0
        implicitHeight: band
        height: implicitHeight
        visible: height > 0
        Item { id: lead }
    }
    Component.onCompleted: {
        console.log(row.visible, row.height)
        outer.visible = false
        console.log(row.visible, row.height)
        outer.visible = true
        console.log(row.visible, row.height)
        Qt.quit()
    }
}
