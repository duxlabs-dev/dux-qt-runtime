import QtQuick

// Why a picture doesn't come.
Item {
    id: root

    property var todo: ["Image|gone.png", "Image|gone/%20a.svg", "Image|image_complaints.qml", "Image|image://nobody/a b",
        "Image|data:image/png;base64,aaaa", "Image|http://127.0.0.1:1/x.png", "AnimatedImage|gone.gif",
        "AnimatedImage|image_complaints.qml", "BorderImage|gone.png"]
    property var now: null

    function next() {
        now?.destroy();
        if (!todo.length)
            return Qt.quit();
        const [kind, source] = todo.shift().split("|");
        console.log(kind);
        now = Qt.createQmlObject(`import QtQuick; ${kind} { asynchronous: true }`, root, "made");
        now.statusChanged.connect(() => {
            if (now.status === Image.Error)
                Qt.callLater(next);
        });
        now.source = source;
    }

    Component.onCompleted: next()
}
