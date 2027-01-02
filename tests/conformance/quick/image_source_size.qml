import QtQuick
Item {
    id: root
    component Picture: Image {
        property string name
        property int changes: 0
        onSourceSizeChanged: changes++
    }
    Picture { name: "plain"; source: "image_source_size/wide.svg" }
    Picture { name: "0x0"; source: "image_source_size/wide.svg"; sourceSize: Qt.size(0, 0) }
    Picture { name: "-1x-1"; source: "image_source_size/wide.svg"; sourceSize: Qt.size(-1, -1) }
    Picture { name: "-1x10"; source: "image_source_size/wide.svg"; sourceSize: Qt.size(-1, 10) }
    Picture { name: "80x-1"; source: "image_source_size/wide.svg"; sourceSize: Qt.size(80, -1) }
    Picture { name: "80x0"; source: "image_source_size/wide.svg"; sourceSize: Qt.size(80, 0) }
    Picture { name: "width"; source: "image_source_size/wide.svg"; sourceSize.width: 80 }
    Picture { name: "no source" }
    Picture { name: "no picture"; source: "image_source_size/missing.svg"; sourceSize: Qt.size(0, 0) }
    property var steps: [
        ["start", p => {}],
        ["0x0", p => p.sourceSize = Qt.size(0, 0)],
        ["another", p => p.source = "image_source_size/tall.svg"],
        ["reset", p => p.sourceSize = undefined],
        ["width", p => p.sourceSize.width = 7],
        ["-1x12", p => p.sourceSize = Qt.size(-1, 12)],
        ["none", p => p.source = ""],
        ["none, reset", p => p.sourceSize = undefined]
    ]
    property int step: 0
    Timer {
        running: true
        repeat: true
        interval: 10
        onTriggered: {
            const all = root.children.filter(p => p.name)
            if (all.some(p => p.status === Image.Loading)) return
            for (const p of all)
                console.log(root.steps[root.step][0], p.name, p.sourceSize.width, p.sourceSize.height, p.implicitWidth, p.implicitHeight, p.status, p.changes)
            if (++root.step === root.steps.length) return Qt.quit()
            all.forEach(root.steps[root.step][1])
        }
    }
}
