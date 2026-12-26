import QtQuick
import QtQuick.Controls.Material
import QtQuick.Shapes

Item {
    id: frame
    required property Item field
    required property real gap
    /// Where the gap starts: around the prompt, which stands where the text does.
    readonly property real start: field.horizontalAlignment === TextInput.AlignHCenter ? (width - gap) / 2
                                  : field.horizontalAlignment === TextInput.AlignRight ? width - 12 - gap : 12
    implicitWidth: 120
    implicitHeight: field.Material.textFieldHeight
    readonly property bool filled: field.Material.containerStyle === Material.Filled
    readonly property real weight: field.activeFocus ? 2 : 1
    readonly property color ink: field.activeFocus ? field.Material.accent : field.Material.frameColor
    Rectangle {
        visible: frame.filled
        anchors.fill: parent
        color: frame.field.Material.textFieldFilledContainerColor
        topLeftRadius: 4
        topRightRadius: 4
        Rectangle {
            anchors.bottom: parent.bottom
            width: parent.width
            height: frame.weight
            color: frame.ink
        }
    }
    // Leave room for the floating prompt without painting over the surface behind it.
    Shape {
        id: outline
        visible: !frame.filled
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        readonly property real inset: frame.weight / 2
        readonly property real edgeX: width - inset
        readonly property real edgeY: height - inset
        ShapePath {
            fillColor: "transparent"
            strokeColor: frame.ink
            strokeWidth: frame.weight
            capStyle: ShapePath.FlatCap
            PathSvg {
                path: "M " + (frame.start + frame.gap) + " " + outline.inset
                      + " H " + (outline.edgeX - 4) + " q 4 0 4 4"
                      + " V " + (outline.edgeY - 4) + " q 0 4 -4 4"
                      + " H " + (outline.inset + 4) + " q -4 0 -4 -4"
                      + " V " + (outline.inset + 4) + " q 0 -4 4 -4 H " + frame.start
            }
        }
    }
}
