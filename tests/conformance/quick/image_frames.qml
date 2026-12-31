import QtQuick

// An Image shows the first frame of an animation, whatever its currentFrame. Only a GIF and a WebP have more.
Item {
    id: root

    readonly property string cut: "data:image/gif;base64,R0lGODlhBAACAJEAAAAAAP8AAAD/AAAA/yH5BAQKAAAALAAAAAAEAAIAAAIFTJgwYVIAIfkEBAoAAAAsAAAAAAQAAgAAAgWUKFGiVAAh+QQECgAAACwAAAAABAACAAACBdy4"
    property var todo: ["../sprites/frames/colors.gif", "../sprites/frames/colors.webp", "../sprites/frames/colors.png", cut]

    function next() {
        if (!todo.length)
            return Qt.quit();
        const url = todo.shift();
        console.log(url.split("/").pop().slice(0, 10));
        picture.source = url;
    }

    Image {
        id: picture

        asynchronous: true
        currentFrame: 2
        onCurrentFrameChanged: console.log("currentFrame", currentFrame)
        onStatusChanged: if (status === Image.Ready) {
            Qt.callLater(() => {
                console.log(frameCount, currentFrame, implicitWidth, implicitHeight);
                for (const frame of [0, 1, 7, -1])
                    currentFrame = frame;
                console.log(frameCount, currentFrame);
                Qt.callLater(root.next);
            });
        }
    }

    Component.onCompleted: next()
}
