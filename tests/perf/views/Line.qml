import QtQuick
import QtQuick.Layouts

/// A row as apps have them: an icon, a text that takes the rest, a badge that some hide, and a button.
Item {
    id: line
    required property int index
    width: 400
    height: 40
    RowLayout {
        anchors.fill: parent
        anchors.margins: 4
        spacing: 8
        Rectangle {
            implicitWidth: 24
            implicitHeight: 24
        }
        Text {
            text: "Row " + line.index
            elide: Text.ElideRight
            Layout.fillWidth: true
        }
        Rectangle {
            visible: line.index % 3 === 0
            width: 16 + line.index % 5
            height: 16
        }
        Rectangle {
            Layout.preferredWidth: 32
            Layout.fillHeight: true
        }
    }
}
