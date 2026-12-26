import QtQuick

Item {
    id: root
    property alias tint: inner.color
    property alias size: inner.font.pixelSize
    property alias label: inner.text
    property alias wide: inner.width
    property string base: "green"
    property int step: 1

    Text {
        id: inner
        color: root.base
        text: "inner " + root.step
        width: root.step * 10
        font.pixelSize: root.step + 10
    }
}
