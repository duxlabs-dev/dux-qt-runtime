pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Effects
import QtQuick.Shapes
import Quickshell.Widgets
import Qt5Compat.GraphicalEffects as Effects

// Shapes, shadows, shaders, pictures and what moves them.
Item {
    PinchHandler { target: null; onActiveScaleChanged: gradient.scale = activeScale }
    Effects.OpacityMask { x: 620; width: 100; height: 100; source: gradient; maskSource: mask }
    Effects.ColorOverlay { x: 620; y: 120; width: 48; height: 48; source: overlaid; color: Colors.accent }
    Image { id: overlaid; source: "drawing.svg"; sourceSize: Qt.size(48, 48); visible: false }
    Loader { x: 620; y: 200; source: "Icon.qml"; onLoaded: { item.text = "star"; item.size = 40; item.filled = true } }
    Text { x: 620; y: 260; text: `${wide.width.toFixed(1)} ${tall.height}`; color: Colors.ink; TextMetrics { id: wide; text: "Width"; font.pixelSize: 20 } FontMetrics { id: tall; font.pixelSize: 20 } }
    Shape {
        width: 300
        height: 200
        preferredRendererType: Shape.CurveRenderer
        ShapePath { strokeColor: Colors.accent; strokeWidth: 3; capStyle: ShapePath.RoundCap; fillColor: "transparent"; PathAngleArc { centerX: 80; centerY: 80; radiusX: 60; radiusY: 60; startAngle: -90; sweepAngle: turn.value } }
        ShapePath { strokeWidth: 0; fillGradient: LinearGradient { x2: 100; y2: 100; GradientStop { position: 0; color: Colors.accent } GradientStop { position: 1; color: Colors.ink } } PathSvg { path: "M160 20l40 0c20 0 30 20 20 40s-20 40-40 40-30-30-40-40 0-40 20-40z" } }
        ShapePath { startX: 20; startY: 180; fillColor: "transparent"; strokeColor: Colors.ink; PathLine { x: 100; y: 160 } PathQuad { x: 180; y: 180; controlX: 140; controlY: 130 } PathCubic { x: 280; y: 170; control1X: 200; control1Y: 200; control2X: 240; control2Y: 120 } PathArc { x: 290; y: 190; radiusX: 10; radiusY: 10 } }
    }
    NumberAnimation { id: turn; property real value: 270; target: turn; property: "value"; from: 0; to: 360; duration: 300; running: true }
    Rectangle {
        id: gradient
        x: 320; width: 160; height: 120; radius: 20; topLeftRadius: 4
        gradient: Gradient { orientation: Gradient.Horizontal; GradientStop { position: 0; color: Colors.accent } GradientStop { position: 1; color: Colors.surface } }
        layer.enabled: true
        layer.effect: MultiEffect { maskEnabled: true; maskSource: mask; blurEnabled: true; blur: 0.4 }
    }
    Rectangle { id: mask; width: 160; height: 120; radius: 60; visible: false; layer.enabled: true }
    ShaderEffect {
        x: 320; y: 140; width: 160; height: 120
        property var source: ShaderEffectSource { sourceItem: gradient; live: false }
        property color tint: Colors.accent
        fragmentShader: "../../../crates/dux-qsb/tests/data/64.frag.qsb"
    }
    Canvas {
        x: 20; y: 240; width: 200; height: 120
        onPaint: {
            const c = getContext("2d")
            c.reset()
            c.fillStyle = Colors.accent
            c.beginPath()
            c.moveTo(10, 100)
            for (let i = 0; i < 10; ++i)
                c.lineTo(10 + i * 18, 60 + Math.sin(i) * 40)
            c.stroke()
            c.arc(100, 60, 20, 0, Math.PI * 2)
            c.fill()
        }
    }
    RectangularShadow { x: 240; y: 280; width: 100; height: 60; radius: 12; blur: 20; color: "#80000000" }
    IconImage { x: 520; implicitSize: 48; source: Qt.resolvedUrl("drawing.svg"); mipmap: true }
    Image { x: 520; y: 60; source: "../../conformance/quick/visual_image/sample.svg"; sourceSize.width: 128; fillMode: Image.PreserveAspectCrop; width: 80; height: 80; smooth: true }
    Slider { x: 360; y: 300; width: 240; value: 0.4; from: 0; to: 1; stepSize: 0.01 }
    Item {
        x: 520; y: 160; width: 60; height: 60
        transform: [Rotation { origin.x: 30; origin.y: 30; angle: 20 }, Scale { xScale: 1.2 }]
        RotationAnimation on rotation { from: 0; to: 360; duration: 500; loops: 2 }
        SpringAnimation on scale { to: 1.2; spring: 3; damping: 0.3 }
        Rectangle { anchors.fill: parent; antialiasing: true; color: Colors.accent }
    }
}
