import QtQuick
import Qt5Compat.GraphicalEffects

Item {
    id: root

    width: 60
    height: 40

    Rectangle {
        id: masked

        width: 40
        height: 20
        layer.enabled: true
        layer.effect: OpacityMask {
            maskSource: Rectangle {
                width: 40
                height: 20
                radius: 6
            }
            Component.onCompleted: console.log("effect", source !== null, invert, cached)
        }
    }

    OpacityMask {
        id: mask
    }

    ColorOverlay {
        id: overlay

        source: masked
    }

    Component.onCompleted: {
        for (const name of ["source", "maskSource", "cached", "invert", "width"])
            console.log(name, mask[name]);
        for (const name of ["color", "cached", "width"])
            console.log(name, overlay[name]);
        console.log(overlay.source === masked);
        overlay.color = "#80ff0000";
        console.log(overlay.color);
        Qt.quit();
    }
}
