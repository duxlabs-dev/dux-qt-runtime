import QtQuick

// A sign from a font of icons that follows its color and size.
Text {
    property real size: 20
    property bool filled
    font { pixelSize: size; family: Colors.icons; variableAxes: ({ FILL: filled ? 1 : 0, wght: filled ? 500 : 400, opsz: size }) }
    color: Colors.ink
    Accessible.ignored: true
    renderType: Text.NativeRendering
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
    Behavior on color { ColorAnimation { duration: Colors.quick } }
}
