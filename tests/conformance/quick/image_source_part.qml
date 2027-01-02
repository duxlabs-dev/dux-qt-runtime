import QtQuick

// A size with a part left open, in each way to fill, and what a handler sees while the picture changes.
Item {
    id: root
    property bool tells: false
    component Picture: Image {
        source: "image_source_size/wide.svg"
    }
    Repeater {
        id: all
        model: {
            const sizes = [[-1, 10], [80, -1], [-5, 10], [80, -5], [0, 10], [80, 0], [-1, 0], [0, -1], [-1, -1], [80, 10]];
            const list = [];
            for (const s of sizes)
                for (const m of [Image.Stretch, Image.PreserveAspectFit, Image.PreserveAspectCrop, Image.Tile, Image.Pad])
                    list.push([s[0], s[1], m]);
            return list;
        }
        Picture { required property var modelData; fillMode: modelData[2]; sourceSize: Qt.size(modelData[0], modelData[1]) }
    }
    Picture {
        id: told
        onSourceSizeChanged: if (root.tells) console.log("sourceSize", sourceSize.width, implicitWidth)
        onImplicitWidthChanged: if (root.tells) console.log("implicitWidth", sourceSize.width, implicitWidth)
        onStatusChanged: if (root.tells && status !== Image.Loading) console.log("status", sourceSize.width, implicitWidth, status)
    }
    Picture {
        id: fallback
        source: "image_source_size/missing.svg"
        onStatusChanged: if (status === Image.Error) source = "image_source_size/wide.svg"
    }
    property int step: 0
    Timer {
        running: true
        repeat: true
        interval: 30
        onTriggered: {
            const pictures = [told, fallback];
            for (let i = 0; i < all.count; i++)
                pictures.push(all.itemAt(i));
            if (pictures.some(p => p.status === Image.Loading))
                return;
            if (step === 0) {
                for (const p of pictures.slice(2))
                    console.log(p.modelData, p.sourceSize.width, p.sourceSize.height, p.implicitWidth, p.implicitHeight);
                console.log("fallback", fallback.status, fallback.implicitWidth);
                tells = true;
                told.source = "image_source_size/tall.svg";
            } else if (step === 1) {
                told.source = "";
            } else if (step === 2) {
                told.source = "image_source_size/missing.svg";
            } else {
                Qt.quit();
            }
            step++;
        }
    }
}
