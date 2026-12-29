import QtQuick
import Qt5Compat.GraphicalEffects.private

Item {
    id: root

    property bool cached: false
    property real horizontalOffset: 0
    property real verticalOffset: 0
    property real horizontalRadius: width
    property real verticalRadius: height
    property real angle: 0
    property var source
    property Gradient gradient: Gradient {
        GradientStop { position: 0; color: "white" }
        GradientStop { position: 1; color: "black" }
    }

    SourceProxy {
        id: mask

        input: root.source
    }

    ShaderEffectSource {
        id: ramp

        visible: false
        sourceItem: Rectangle {
            width: 1
            height: 256
            gradient: root.gradient
        }
    }

    ShaderEffect {
        property var source: mask.output
        property var colors: ramp
        property bool masked: !!root.source
        property point extent: Qt.point(width, height)
        property point offset: Qt.point(root.horizontalOffset, root.verticalOffset)
        property point radii: Qt.point(root.horizontalRadius, root.verticalRadius)
        property real radians: root.angle * Math.PI / 180

        anchors.fill: parent
        fragmentShader: "qrc:/effects/radial_gradient.frag"
        layer.enabled: root.cached
    }
}
