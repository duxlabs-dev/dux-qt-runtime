import QtQuick
import Qt5Compat.GraphicalEffects.private

Item {
    id: root

    property var source
    property var maskSource
    property bool cached: false
    property bool invert: false

    SourceProxy {
        id: picture

        input: root.source
    }

    SourceProxy {
        id: mask

        input: root.maskSource
    }

    ShaderEffect {
        property var source: picture.output
        property var maskSource: mask.output
        property real inverted: root.invert ? 1 : 0

        anchors.fill: parent
        fragmentShader: "qrc:/effects/opacity_mask.frag"
        layer.enabled: root.cached
    }
}
