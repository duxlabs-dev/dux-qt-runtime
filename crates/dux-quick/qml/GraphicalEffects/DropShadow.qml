import QtQuick
import Qt5Compat.GraphicalEffects.private

Item {
    id: root

    property alias source: blur.source
    property alias radius: blur.radius
    property alias samples: blur.samples
    property alias color: blur.color
    property real horizontalOffset: 0
    property real verticalOffset: 0
    property alias spread: blur.spread
    property alias cached: blur.cached
    property alias transparentBorder: blur.transparentBorder

    Blur {
        id: blur

        x: root.horizontalOffset
        y: root.verticalOffset
        width: root.width
        height: root.height
        shadow: true
        transparentBorder: true
    }

    ShaderEffect {
        property var source: blur.texture

        anchors.fill: parent
    }
}
