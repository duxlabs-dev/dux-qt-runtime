import QtQuick

Canvas {
    width: 70; height: 40
    Component.onCompleted: {
        console.log(available, contextType, renderTarget, renderStrategy)
        console.log(canvasSize.width, canvasSize.height, tileSize.width, tileSize.height)
        console.log(canvasWindow.x, canvasWindow.y, canvasWindow.width, canvasWindow.height)
        Qt.quit()
    }
}
