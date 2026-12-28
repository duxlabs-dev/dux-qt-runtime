import QtQuick

Path {
    startX: 2; startY: 3
    PathLine { relativeX: 8; y: 3 }
    PathLine { relativeY: 8; x: 10 }
    Component.onCompleted: {
        console.log(closed, scale.width, scale.height)
        let a = pointAtPercent(0.25)
        let b = pointAtPercent(0.75)
        console.log(a.x,a.y,b.x,b.y)
        Qt.quit()
    }
}
