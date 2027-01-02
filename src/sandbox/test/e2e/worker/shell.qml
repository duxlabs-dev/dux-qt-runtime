import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Sandbox

ShellRoot {
	SandboxWindow {
		name: "main"
		implicitWidth: SandboxHost.context.width ?? 120
		implicitHeight: 80

		Rectangle {
			anchors.fill: parent
			color: SandboxHost.context.color ?? "black"
			focus: true
			onActiveFocusChanged: SandboxHost.send("focus", {
				active: activeFocus
			})

			Keys.onPressed: event => SandboxHost.send("key", {
				text: event.text,
				key: event.key
			})

			PopupWindow {
				id: menu

				grabFocus: true
				anchor.item: area
				implicitWidth: 40
				implicitHeight: 30
			}

			MouseArea {
				id: area

				anchors.fill: parent
				acceptedButtons: Qt.AllButtons
				hoverEnabled: true
				onPressed: mouse => menu.visible = mouse.button === Qt.MiddleButton
				onPressedChanged: SandboxHost.send("pressed", {
					pressed: pressed
				})
				onClicked: mouse => SandboxHost.send("clicked", {
					x: mouse.x,
					y: mouse.y,
					button: mouse.button
				})
				onContainsMouseChanged: SandboxHost.send("hover", {
					inside: containsMouse
				})
			}
		}

		onWidthChanged: SandboxHost.send("resized", {
			width: width,
			height: height
		})

		onDevicePixelRatioChanged: SandboxHost.send("scale", {
			ratio: devicePixelRatio
		})
		Component.onCompleted: SandboxHost.send("scale", {
			ratio: devicePixelRatio
		})
	}

	SandboxWindow {
		name: "second"
		implicitWidth: 40
		implicitHeight: 20
		color: "#00ff00"
	}

	Process {
		id: probe
		stdout: StdioCollector {
			onStreamFinished: SandboxHost.send("probed", {
				output: text
			})
		}
	}

	Connections {
		target: SandboxHost

		function onMessage(name, data) {
			if (name === "probe") {
				probe.command = ["sh", "-c", data.script];
				probe.running = true;
			} else if (name === "call") {
				SandboxHost.call(data.name, data.args, (result, error) => SandboxHost.send("called", {
					result: result ?? null,
					error: error ?? null
				}));
			}
		}
	}
}
