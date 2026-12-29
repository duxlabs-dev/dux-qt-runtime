import QtQuick
import Qt5Compat.GraphicalEffects.private

Item {
    id: root

    property var source
    property int samples: 9
    property real radius: Math.floor(samples / 2)
    property real deviation: (radius + 1) / 3.3333
    property bool transparentBorder: false
    property bool cached: false
    property bool shadow: false
    property color color: "black"
    property real spread: 0

    readonly property var texture: picture.output
    readonly property int pixelScale: Math.max(1, Math.ceil(Screen.devicePixelRatio))
    readonly property int padding: transparentBorder ? Math.ceil(radius) : 0

    SourceProxy {
        id: picture

        input: root.source
    }

    component Pass: ShaderEffect {
        property var source
        property point axis
        property real padding: root.padding
        property int taps: root.radius > 0 && root.deviation > 0 ? Math.floor(root.samples / 2) : 0
        property real stride: taps > 0 ? root.radius / taps / (root.shadow ? 1 : root.pixelScale) : 0
        property real falloff: taps > 0 ? Math.exp(-0.5 / (root.deviation * root.deviation)) : 0
        property bool paired: taps === root.radius && (!root.shadow || root.pixelScale === 1)
        property bool shadow: root.shadow
        property color tint: "white"
        property real threshold: Math.max(0.02, Math.min(0.98, 1 - 0.98 * root.spread))

        fragmentShader: "qrc:/effects/gaussian.frag"
    }

    ShaderEffectSource {
        id: intermediate

        visible: false
        sourceItem: Pass {
            width: root.width + 2 * root.padding
            height: root.height
            axis: Qt.point(1 / Math.max(1, root.width), 0)
            source: root.texture
        }
    }

    Pass {
        x: -root.padding
        y: -root.padding
        width: root.width + 2 * root.padding
        height: root.height + 2 * root.padding
        axis: Qt.point(0, 1 / Math.max(1, root.height))
        source: intermediate
        tint: root.color
        layer.enabled: root.cached
    }
}
