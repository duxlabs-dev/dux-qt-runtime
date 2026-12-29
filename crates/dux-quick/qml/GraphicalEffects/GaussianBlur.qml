import QtQuick
import Qt5Compat.GraphicalEffects.private

Item {
    property alias source: blur.source
    property alias radius: blur.radius
    property alias samples: blur.samples
    property alias deviation: blur.deviation
    property alias transparentBorder: blur.transparentBorder
    property alias cached: blur.cached

    Blur {
        id: blur

        anchors.fill: parent
    }
}
