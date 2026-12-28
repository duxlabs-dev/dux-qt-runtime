import QtQuick

Item {
    Image { id: i; width: 100; height: 50 }
    BorderImage { id: b }
    Rectangle { id: r; radius: 5; topLeftRadius: 0; topRightRadius: 0; bottomLeftRadius: 0; bottomRightRadius: 0 }
    Component.onCompleted: {
        console.log(i.status,i.progress,i.paintedWidth,i.paintedHeight,i.autoTransform,i.sourceSize.width,i.sourceSize.height)
        console.log(b.border.top,b.border.bottom,b.border.left,b.border.right,b.horizontalTileMode,b.verticalTileMode)
        console.log(r.antialiasing)
        Qt.quit()
    }
}
