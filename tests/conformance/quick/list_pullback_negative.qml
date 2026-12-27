import QtQuick

ListView {
    width: 100; height: 100
    headerPositioning: ListView.PullBackHeader
    footerPositioning: ListView.PullBackFooter
    header: Item { height: -10 }
    footer: Item { height: -10 }
    model: 3
    delegate: Item { height: 50 }
    Component.onCompleted: {
        contentY = 20
        console.log(headerItem.height, footerItem.height, headerItem.y, footerItem.y, contentY)
        contentY = NaN
        console.log(contentY)
        Qt.quit()
    }
}
