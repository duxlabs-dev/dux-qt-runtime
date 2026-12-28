pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Mpris
import Quickshell.Services.SystemTray
import Quickshell.Services.UPower
import Quickshell.Wayland
import Quickshell.Widgets

// A bar on each screen, as a shell has it.
Variants {
    id: root
    required property date now
    model: Quickshell.screens
    delegate: PanelWindow {
        id: bar
        required property var modelData
        readonly property var player: Mpris.players.values.find(p => p.isPlaying) ?? null
        screen: modelData
        anchors { top: true; left: true; right: true }
        implicitHeight: 36
        exclusiveZone: height
        color: "transparent"
        WlrLayershell.namespace: "order:bar"
        WlrLayershell.layer: WlrLayer.Top
        mask: Region { item: strip }

        Rectangle {
            id: strip
            anchors { fill: parent; margins: 3 }
            radius: 10
            color: Colors.faded(Colors.surface, 0.8)
            RowLayout {
                anchors { fill: parent; leftMargin: 8; rightMargin: 8 }
                Icon { text: "list"; size: 18 }
                Text { Layout.fillWidth: true; elide: Text.ElideRight; color: Colors.ink; text: bar.player?.trackTitle ?? qsTr("%1 on %2").arg("Nothing").arg(bar.modelData?.name ?? "") }
                Repeater {
                    model: SystemTray.items
                    WrapperMouseArea { required property SystemTrayItem modelData; IconImage { implicitSize: 18; source: parent.modelData.icon } }
                }
                WrapperRectangle {
                    margin: 4
                    radius: 6
                    color: Colors.raised
                    Text { color: Colors.ink; font.family: "monospace"; text: Qt.formatDateTime(root.now, "ddd hh:mm") + (UPower.displayDevice?.isLaptopBattery ? " " + Math.round(UPower.displayDevice.percentage * 100) + "%" : "") }
                }
            }
        }
    }
}
