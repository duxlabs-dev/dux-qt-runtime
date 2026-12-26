import QtQuick
import QtQuick.Shapes

Item {
    property alias rows: rows
    Repeater {
        id: rows
        model: 4
        Item {
            id: row
            required property int index
            transform: [Rotation { origin.x: 5; origin.y: 5; angle: 90 + row.index }, Scale { xScale: 2 + row.index }, Translate { x: row.index }, Matrix4x4 {}, Shear { xFactor: row.index / 10 }]
            Shape { width: row.index; ShapePath { strokeWidth: row.index; PathLine { x: row.index } PathArc { x: row.index } PathCubic {} PathQuad {} PathSvg {} PathAngleArc {} } }
            Rectangle { width: row.index; gradient: Gradient { GradientStop { color: "red"; position: row.index / 4 } } }
            Text { text: row.index } TextInput { text: row.index } TextEdit { text: row.index } Image { width: row.index } BorderImage { width: row.index } Item { x: row.index }
            MouseArea { width: row.index } Row { x: row.index } Column { x: row.index } Grid { x: row.index } Flow { x: row.index } Flickable { x: row.index } ListView { x: row.index }
            GridView { x: row.index } PathView { x: row.index } Loader { x: row.index } FocusScope { x: row.index } Flipable { x: row.index } ShaderEffectSource { x: row.index }
            TapHandler { margin: row.index } HoverHandler { margin: row.index } DragHandler { margin: row.index } WheelHandler { margin: row.index } PointHandler { margin: row.index } PinchHandler { margin: row.index }
            Timer { interval: row.index } Connections { ignoreUnknownSignals: row.index } Binding { when: row.index > 9 } Shortcut { enabled: row.index }
            NumberAnimation { to: row.index } ColorAnimation { duration: row.index } RotationAnimation { to: row.index } SequentialAnimation { loops: row.index } ParallelAnimation { loops: row.index } PauseAnimation { duration: row.index }
            SpringAnimation { to: row.index } SmoothedAnimation { to: row.index } PropertyAction { property: "x" + row.index } FontMetrics { font.pixelSize: 9 + row.index } TextMetrics { text: row.index }
            states: State { name: "a" + row.index; PropertyChanges { target: row; x: row.index } AnchorChanges { target: row } }
            transitions: Transition { from: "a" + row.index }
        }
    }
}
