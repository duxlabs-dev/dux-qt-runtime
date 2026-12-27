import QtQuick

// A source without an extension finds the picture that has one, the first by name. One after the other, as each tells
// when it is done.
Item {
    Image {
        id: one
        property var names: ["a", "b", "c", "d", "h", "f.x", "b.jp", "none"]
        onStatusChanged: {
            if (status !== Image.Ready && status !== Image.Error)
                return
            console.log(status, implicitWidth, String(source).split("/").pop())
            Qt.callLater(next)
        }
        function next() {
            if (names.length)
                source = "image_unnamed_format/" + names.shift()
            else
                border.source = "image_unnamed_format/d"
        }
        Component.onCompleted: next()
    }
    BorderImage {
        id: border
        onStatusChanged: {
            if (status !== BorderImage.Ready)
                return
            console.log("border", implicitWidth)
            animated.source = "image_unnamed_format/d"
        }
    }
    AnimatedImage {
        id: animated
        onStatusChanged: {
            if (status !== AnimatedImage.Ready)
                return
            console.log("animated", implicitWidth)
            Qt.quit()
        }
    }
}
