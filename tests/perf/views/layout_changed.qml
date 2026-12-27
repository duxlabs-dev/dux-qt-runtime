import QtQuick
import QtQuick.Layouts

Count {
    steps: 1000
    act: n => {
        icon.implicitWidth = 20 + n % 7;
        badge.width = 16 + n % 5;
        badge.visible = n % 4 > 0;
        line.ensurePolished();
        v.contentY = label.x + badge.x;
    }
    Item {
        id: v
        property int count: line.children.length
        property int currentIndex: 0
        property real contentY
        width: 400
        height: 40
        RowLayout {
            id: line
            anchors.fill: parent
            Rectangle {
                id: icon
                implicitWidth: 20
                implicitHeight: 24
            }
            Text {
                id: label
                text: "Row"
                Layout.fillWidth: true
            }
            Rectangle {
                id: badge
                width: 16
                height: 16
            }
        }
    }
}
