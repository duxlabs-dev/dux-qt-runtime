import QtQuick
import QtQuick.Layouts

// Frames come between the steps of an asynchronous creation. A layout waits for its end to ask for sizes.
Window {
    id: root
    width: 300; height: 300; visible: true
    function busy(ms: int): int { const end = Date.now() + ms; while (Date.now() < end); return 12 }
    component Card: Item {
        id: card
        property string shortcut
        property int slow: root.busy(6)
        width: 264; height: 30
        RowLayout {
            anchors.fill: parent; spacing: 8
            Item { implicitWidth: 18; implicitHeight: 18; Layout.alignment: Qt.AlignVCenter }
            Item { Layout.fillWidth: true; property int slow: root.busy(6) }
            Rectangle {
                id: badge
                width: inner.implicitWidth + 12; height: inner.implicitHeight + 6; Layout.alignment: Qt.AlignVCenter
                property int slow: root.busy(6)
                Item { id: inner; implicitWidth: 6 + root.busy(3) - 12; implicitHeight: 8 }
            }
        }
        function tell(): void { console.log(shortcut, badge.x, badge.y, badge.width, badge.height) }
    }
    Loader {
        asynchronous: true
        sourceComponent: Column { Repeater { id: r; model: 6; Card { required property int index; shortcut: index } }
            property alias cards: r }
        onLoaded: Qt.callLater(() => { for (let n = 0; n < 6; n++) item.cards.itemAt(n).tell(); Qt.quit() })
    }
}
