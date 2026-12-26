import QtQuick

Item {
    id: label
    required property Item control
    required property color ink
    readonly property bool vertical: control.display === 3
    readonly property bool caption: control.display !== 0 && control.text.length > 0
    readonly property bool graphic: control.display !== 1 && control.icon.source.toString().length > 0
    readonly property real gap: caption && graphic ? control.spacing : 0
    readonly property real iw: graphic ? icon.width : 0
    readonly property real ih: graphic ? icon.height : 0
    readonly property real tw: caption ? title.implicitWidth : 0
    readonly property real th: caption ? title.implicitHeight : 0
    implicitWidth: vertical ? Math.max(iw, tw) : iw + gap + tw
    implicitHeight: vertical ? ih + gap + th : Math.max(ih, th)

    Image {
        id: icon
        source: label.graphic ? label.control.icon.source : ""
        visible: label.graphic
        width: label.control.icon.width
        height: label.control.icon.height
        fillMode: Image.PreserveAspectFit
        x: label.vertical ? (parent.width - width) / 2
             : label.control.mirrored ? (parent.width + label.implicitWidth) / 2 - width
             : (parent.width - label.implicitWidth) / 2
        y: (parent.height - (label.vertical ? label.implicitHeight : height)) / 2
    }
    Text {
        id: title
        visible: label.caption
        text: label.control.text
        font: label.control.font
        color: label.ink
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        x: label.vertical || label.control.mirrored ? 0 : label.iw + label.gap
        y: label.vertical ? label.ih + label.gap : 0
        width: Math.max(0, parent.width - (label.vertical ? 0 : label.iw + label.gap))
        height: Math.max(0, parent.height - y)
    }
}
