import QtQuick

Window {
    id: win
    width: 400; height: 300; visible: true
    Flickable {
        id: f; width: 100; height: 60; contentWidth: 200; contentHeight: 200
        flickableDirection: Flickable.HorizontalFlick
        Item { id: child; x: 5; y: 10; width: 8; height: 9 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            f.contentY = 40
            console.log(f.contentX, f.contentY, f.contentWidth, f.contentHeight, f.atYBeginning, f.atYEnd)
            console.log(f.visibleArea.xPosition, f.visibleArea.yPosition, f.visibleArea.widthRatio, f.visibleArea.heightRatio)
            console.log(child.parent === f.contentItem, child.mapToItem(f,0,0))
            Qt.quit()
        }
    }
}
