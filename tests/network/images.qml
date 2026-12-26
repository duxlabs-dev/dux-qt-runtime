import QtQuick
Item {
    property int seconds: 20
    id: root
    property int ready: 0
    property int bad: 0
    Repeater {
        model: 1500
        Image {
            required property int index
            asynchronous: true
            cache: false
            source: "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'><rect width='8' height='" + (index % 8 + 1) + "'/></svg>"
            onStatusChanged: { if (status === Image.Ready) root.ready++; else if (status === Image.Error) root.bad++ }
        }
    }
    property bool done: ready + bad === 1500
    onDoneChanged: if (done) console.log("ready", ready, "failed", bad)
}
