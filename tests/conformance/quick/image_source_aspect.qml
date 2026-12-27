import QtQuick
Item {
    id: root
    property var images: []
    Component {
        id: picture
        Image { width: 60; height: 60; asynchronous: true }
    }
    Component.onCompleted: {
        for (const mode of [Image.Stretch, Image.PreserveAspectFit, Image.PreserveAspectCrop]) {
            for (const width of [12, 32, 64])
                images.push(picture.createObject(root, {source: "visual_image/sample.png", fillMode: mode, sourceSize: Qt.size(width, 16)}))
        }
    }
    Timer {
        running: true
        repeat: true
        interval: 20
        onTriggered: {
            if (root.images.some(i => i.status !== Image.Ready)) return
            for (const i of root.images)
                console.log(i.fillMode, i.implicitWidth, i.implicitHeight, i.sourceSize.width,
                    i.sourceSize.height, i.paintedWidth, i.paintedHeight)
            Qt.quit()
        }
    }
}
