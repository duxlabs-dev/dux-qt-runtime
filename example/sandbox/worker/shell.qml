import QtQuick
import Quickshell
import Quickshell.Sandbox

ShellRoot {
	SandboxWindow {
		name: "pill"
		implicitWidth: label.implicitWidth + 24
		implicitHeight: 24

		Rectangle {
			anchors.fill: parent
			radius: height / 2
			color: area.containsMouse ? Qt.lighter(SandboxHost.context.accent, 1.15) : SandboxHost.context.accent

			Text {
				id: label
				property int clicks: 0
				anchors.centerIn: parent
				color: SandboxHost.context.text
				text: clicks === 0 ? "sandboxed" : "clicked " + clicks
			}

			MouseArea {
				id: area
				anchors.fill: parent
				hoverEnabled: true
				onClicked: {
					label.clicks++;
					SandboxHost.call("say", {
						text: "the worker was clicked " + label.clicks + " times"
					});
				}
			}
		}
	}
}
