import QtQuick
import Qt5Compat.GraphicalEffects.private

Item {
    id: root

    property var source
    property real desaturation: 0
    property bool cached: false

    SourceProxy {
        id: picture

        input: root.source
    }

    ShaderEffect {
        property var source: picture.output
        property real desaturation: root.desaturation

        anchors.fill: parent
        fragmentShader: "qrc:/effects/desaturate.frag"
        layer.enabled: root.cached
    }
}
