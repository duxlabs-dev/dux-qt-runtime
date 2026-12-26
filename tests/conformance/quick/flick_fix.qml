import QtQuick

Flickable {
    id: f; width: 300; height: 1000; contentWidth: 300; contentHeight: 3000
    Component.onCompleted: {
        contentY = 1500; contentHeight = 1200; console.log(contentY)
        contentY = 200; height = 1100; console.log(contentY)
        contentY = 500; topMargin = 3; console.log(contentY)
        contentY = -90; contentHeight = 1300; console.log(contentY)
        interactive = false; contentY = 800; contentHeight = 1200; console.log(contentY, originY)
        contentX = 20; contentWidth = 301; console.log(contentX)
        boundsMovement = Flickable.StopAtBounds; contentY = 800; console.log(contentY, verticalOvershoot, contentItem.y)
        Qt.quit()
    }
}
