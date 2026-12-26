import QtQuick

Flickable {
    id: f; width: 100; height: 50
    Item { id: a; width: 10; height: 10 }
    Component.onCompleted: {
        console.log(contentWidth, contentHeight, contentX, contentY, topMargin, originX, originY, horizontalVelocity, boundsBehavior, boundsMovement, rebound, maximumFlickVelocity, flickDeceleration)
        console.log(moving, flicking, dragging, flickableDirection, interactive, pressDelay, atXEnd, atYEnd, atXBeginning, atYBeginning, pixelAligned, synchronousDrag, acceptedButtons, clip)
        console.log(contentItem.width, contentItem.height, contentItem.x, a.parent === contentItem, children.length, contentItem.children.length, flickableData.length, flickableChildren.length)
        contentY = 30; console.log(contentItem.y, contentY, verticalOvershoot, atYEnd)
        contentHeight = 200; console.log(contentItem.height, atYEnd, visibleArea.heightRatio, visibleArea.yPosition)
        height = 80; console.log(visibleArea.heightRatio, contentItem.height, contentItem.width)
        width = 70; console.log(contentItem.width)
        contentWidth = 500; width = 90; console.log(contentItem.width)
        contentWidth = -1; console.log(contentItem.width)
        Qt.quit()
    }
}
