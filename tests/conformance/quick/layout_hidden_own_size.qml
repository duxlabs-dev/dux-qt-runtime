import QtQuick
import QtQuick.Layouts
// An item that is hidden when a layout first sees it is asked for its own size when it shows.
Window {
    id: root
    width: 300; height: 400; visible: true
    component Card: Item { id: card; property string shortcut; property bool on: true; width: 264; height: 44
        RowLayout { id: line; anchors.fill: parent; anchors.leftMargin: 12; anchors.rightMargin: 12; spacing: 8
            Item { implicitWidth: 18; implicitHeight: 18; Layout.alignment: Qt.AlignVCenter }
            Text { text: "abc"; font.family: "Google Sans Flex"; Layout.fillWidth: true; Layout.alignment: Qt.AlignVCenter }
            Item { visible: !card.on; implicitWidth: 16; implicitHeight: 16 }
            Rectangle { id: badge; width: t.implicitWidth + 12; height: t.implicitHeight + 6; visible: card.shortcut !== "" && card.on; Layout.alignment: Qt.AlignVCenter; Text { id: t; font.family: "Google Sans Flex"; font.pixelSize: 14; anchors.centerIn: parent; text: card.shortcut } } }
        function tell(n) { console.log(n, badge.x, badge.width > 12, badge.height > 6) } }
    Column { Repeater { id: r; model: 2; Card { shortcut: "3" } } }
    Loader { id: l; sourceComponent: Column { property alias r: q; Repeater { id: q; model: 40; Card { shortcut: index } } } }
    property string s: ""
    Card { id: late; shortcut: root.s }
    Item { id: hid; visible: false; Card { id: inHidden; shortcut: root.s } }
    property bool shown: false
    Item { visible: root.shown; Card { id: inShown; shortcut: "5" } }
    function tell() { r.itemAt(1).tell("r"); l.item?.r.itemAt(20).tell("l"); late.tell("late"); inHidden.tell("hidden"); inShown.tell("shown"); }
    property var steps: [() => { s = "4"; shown = true }, tell, () => { s = "44"; hid.visible = true }, () => { tell(); Qt.quit() }]
    property bool stepped: false
    onFrameSwapped: if (stepped) { stepped = false; pause.start() }
    Timer { id: pause; interval: 100; running: true; onTriggered: { root.steps.shift()(); root.stepped = true; root.update() } }
}
