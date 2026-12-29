import QtQuick
import Qt5Compat.GraphicalEffects.private

Item {
    id: root

    property var source
    property color color: "transparent"
    property bool cached: false

    SourceProxy {
        id: picture

        input: root.source
    }

    ShaderEffect {
        property var source: picture.output
        property color color: root.color

        anchors.fill: parent
        fragmentShader: "qrc:/effects/color_overlay.frag"
        layer.enabled: root.cached
    }
}
