import QtQuick

Item {
    id: icon
    required property Item field
    required property color ink
    property bool clear: false
    property bool framed: false
    property int margin: 0
    parent: field
    x: clear !== field.mirrored ? field.width - width - margin : margin
    y: (field.height - height) / 2
    width: framed ? 24 : 48
    height: width
    Rectangle {
        anchors.fill: parent
        visible: icon.framed
        radius: 2
        border.color: "#ababab"
        gradient: Gradient {
            GradientStop { position: 0; color: "#fdfdfd" }
            GradientStop { position: 1; color: "#efefef" }
        }
    }
    Item {
        anchors.centerIn: parent
        width: icon.framed ? 16 : 20
        height: width
        opacity: !icon.enabled && icon.framed ? 0.1 : 1
        Rectangle {
            width: icon.clear ? parent.width : parent.width * 0.8
            height: width
            radius: width / 2
            color: "transparent"
            border.width: 2
            border.color: icon.ink
        }
        Rectangle {
            width: parent.width * 0.45
            height: 2
            rotation: 45
            x: (parent.width - width) / 2 + (icon.clear ? 0 : parent.width * 0.32)
            y: x + (width - height) / 2
            color: icon.ink
        }
        Rectangle {
            visible: icon.clear
            width: parent.width * 0.45
            height: 2
            anchors.centerIn: parent
            rotation: -45
            color: icon.ink
        }
    }
    MouseArea {
        anchors.fill: parent
        onClicked: {
            icon.field.contentItem.forceActiveFocus()
            if (icon.clear) icon.field.clearButtonPressed()
            else icon.field.searchButtonPressed()
        }
    }
}
